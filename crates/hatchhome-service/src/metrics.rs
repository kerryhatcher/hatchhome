//! Service metrics, exported when OpenTelemetry is configured.

use std::sync::OnceLock;

use hatchhome_telemetry::{
    KeyValue,
    metrics::{Counter, Gauge, Histogram},
};

pub struct Metrics {
    requests: Counter<u64>,
    request_seconds: Histogram<f64>,
    zcl_commands: Counter<u64>,
    zcl_command_seconds: Histogram<f64>,
    zigbee_events: Counter<u64>,
    devices: Gauge<u64>,
}

static METRICS: OnceLock<Metrics> = OnceLock::new();

/// The process-wide instruments. Without an exporter they record nothing.
pub fn get() -> &'static Metrics {
    METRICS.get_or_init(|| {
        let meter = hatchhome_telemetry::meter("hatchhome-service");
        Metrics {
            requests: meter
                .u64_counter("hatchhome.requests")
                .with_description("Requests handled on the control socket")
                .build(),
            request_seconds: meter
                .f64_histogram("hatchhome.request.duration")
                .with_unit("s")
                .with_description("Time to handle a control socket request")
                .build(),
            zcl_commands: meter
                .u64_counter("hatchhome.zcl.commands")
                .with_description("ZCL commands sent to devices")
                .build(),
            zcl_command_seconds: meter
                .f64_histogram("hatchhome.zcl.command.duration")
                .with_unit("s")
                .with_description("Time from sending a ZCL command to its device response")
                .build(),
            zigbee_events: meter
                .u64_counter("hatchhome.zigbee.events")
                .with_description("Events reported by the Zigbee host")
                .build(),
            devices: meter
                .u64_gauge("hatchhome.devices")
                .with_description("Devices in the Zigbee host store")
                .build(),
        }
    })
}

impl Metrics {
    pub fn request(&self, action: &'static str, ok: bool, seconds: f64) {
        let attrs = [
            KeyValue::new("action", action),
            KeyValue::new("outcome", outcome(ok)),
        ];
        self.requests.add(1, &attrs);
        self.request_seconds.record(seconds, &attrs);
    }

    pub fn zcl_command(&self, cluster: u16, outcome_label: &'static str, seconds: f64) {
        let attrs = [
            KeyValue::new("cluster", format!("{cluster:#06x}")),
            KeyValue::new("outcome", outcome_label),
        ];
        self.zcl_commands.add(1, &attrs);
        self.zcl_command_seconds.record(seconds, &attrs);
    }

    pub fn zigbee_event(&self, event: String) {
        self.zigbee_events.add(1, &[KeyValue::new("event", event)]);
    }

    pub fn devices(&self, count: usize) {
        self.devices.record(count as u64, &[]);
    }
}

fn outcome(ok: bool) -> &'static str {
    if ok { "ok" } else { "error" }
}
