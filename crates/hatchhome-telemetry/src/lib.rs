//! Shared telemetry setup for the HatchHome service, CLI, and desktop app.
//!
//! [`init`] always installs a `tracing` subscriber that writes readable lines
//! to stderr, so journald and terminals behave as before. When
//! `OTEL_EXPORTER_OTLP_ENDPOINT` is set, it also exports traces, logs, and
//! metrics over OTLP/HTTP (protobuf). Point that variable at a local
//! OpenTelemetry Collector, for example `http://127.0.0.1:4318`. The standard
//! `OTEL_EXPORTER_OTLP_*` and `OTEL_SERVICE_NAME` variables apply as usual.
//!
//! Keep the returned [`Guard`] alive for the life of the program. Dropping it
//! flushes pending data, which short-lived programs such as the CLI need.

use std::{collections::HashMap, env, time::Duration};

pub use opentelemetry::{KeyValue, metrics};

use opentelemetry::{
    global,
    propagation::{Extractor, Injector, TextMapPropagator},
    trace::TracerProvider as _,
};
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter, WithExportConfig};
use opentelemetry_sdk::{
    Resource,
    logs::SdkLoggerProvider,
    metrics::{PeriodicReader, SdkMeterProvider},
    propagation::TraceContextPropagator,
    trace::SdkTracerProvider,
};
use tracing::Span;
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::{
    EnvFilter, Layer,
    filter::{FilterExt as _, filter_fn},
    layer::SubscriberExt,
    util::SubscriberInitExt,
};

/// How long one export may take. Keeps the CLI from hanging when the
/// collector is down.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(3);
/// Metrics are pushed this often by long-running programs.
const METRIC_INTERVAL: Duration = Duration::from_secs(15);

/// Used when `RUST_LOG` is unset. GUI libraries emit a span per redraw at
/// `info`, which would swamp the trace store.
const DEFAULT_FILTER: &str = "info,winit=warn,i_slint_backend_winit=warn,i_slint_core=warn,\
    i_slint_renderer_femtovg=warn,glutin=warn,zbus=warn,accesskit=warn,accesskit_unix=warn";

/// Flushes and shuts down the exporters when dropped.
#[must_use = "dropping the guard immediately flushes and stops telemetry"]
pub struct Guard {
    tracer: Option<SdkTracerProvider>,
    logger: Option<SdkLoggerProvider>,
    meter: Option<SdkMeterProvider>,
}

impl Guard {
    /// Whether data is being exported over OTLP.
    #[must_use]
    pub fn exporting(&self) -> bool {
        self.tracer.is_some()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // Report problems on stderr only: tracing may already be shut down.
        if let Some(Err(error)) = self.meter.take().map(|meter| meter.shutdown()) {
            eprintln!("telemetry: metrics shutdown failed: {error}");
        }
        if let Some(Err(error)) = self.tracer.take().map(|tracer| tracer.shutdown()) {
            eprintln!("telemetry: trace shutdown failed: {error}");
        }
        if let Some(Err(error)) = self.logger.take().map(|logger| logger.shutdown()) {
            eprintln!("telemetry: log shutdown failed: {error}");
        }
    }
}

fn enabled() -> bool {
    let disabled = env::var("OTEL_SDK_DISABLED").is_ok_and(|v| v.eq_ignore_ascii_case("true"));
    let has_endpoint = [
        "OTEL_EXPORTER_OTLP_ENDPOINT",
        "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
    ]
    .iter()
    .any(|name| env::var(name).is_ok_and(|v| !v.trim().is_empty()));
    has_endpoint && !disabled
}

fn resource(service: &'static str) -> Resource {
    let mut builder = Resource::builder()
        .with_service_name(service)
        .with_attribute(KeyValue::new("service.namespace", "hatchhome"))
        .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")));
    if let Ok(host) = env::var("HOSTNAME").or_else(|_| env::var("HOST")) {
        builder = builder.with_attribute(KeyValue::new("host.name", host));
    }
    builder.build()
}

struct Providers {
    tracer: SdkTracerProvider,
    logger: SdkLoggerProvider,
    meter: SdkMeterProvider,
}

fn build_providers(service: &'static str) -> Result<Providers, Box<dyn std::error::Error>> {
    let resource = resource(service);
    let tracer = SdkTracerProvider::builder()
        .with_resource(resource.clone())
        .with_batch_exporter(
            SpanExporter::builder()
                .with_http()
                .with_timeout(EXPORT_TIMEOUT)
                .build()?,
        )
        .build();
    let logger = SdkLoggerProvider::builder()
        .with_resource(resource.clone())
        .with_batch_exporter(
            LogExporter::builder()
                .with_http()
                .with_timeout(EXPORT_TIMEOUT)
                .build()?,
        )
        .build();
    let reader = PeriodicReader::builder(
        MetricExporter::builder()
            .with_http()
            .with_timeout(EXPORT_TIMEOUT)
            .build()?,
    )
    .with_interval(METRIC_INTERVAL)
    .build();
    let meter = SdkMeterProvider::builder()
        .with_resource(resource)
        .with_reader(reader)
        .build();
    Ok(Providers {
        tracer,
        logger,
        meter,
    })
}

/// Install the global tracing subscriber and, when configured, OTLP export.
///
/// `service` becomes the `service.name` resource attribute unless
/// `OTEL_SERVICE_NAME` overrides it. Call once, early in `main`.
pub fn init(service: &'static str) -> Guard {
    global::set_text_map_propagator(TraceContextPropagator::new());
    // `EnvFilter` is not `Clone`, so each layer gets its own copy.
    let level =
        || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        // journald and the terminal already add their own timestamps.
        .without_time();

    let providers = if enabled() {
        match build_providers(service) {
            Ok(providers) => Some(providers),
            Err(error) => {
                eprintln!("telemetry: OTLP export disabled: {error}");
                None
            }
        }
    } else {
        None
    };

    let Some(providers) = providers else {
        tracing_subscriber::registry()
            .with(stderr.with_filter(level()))
            .init();
        return Guard {
            tracer: None,
            logger: None,
            meter: None,
        };
    };

    global::set_meter_provider(providers.meter.clone());
    // The exporters use HTTP libraries that log through `tracing`. Exporting
    // those records would feed the exporter its own output.
    let not_exporter = filter_fn(|meta| {
        let target = meta.target();
        ![
            "hyper",
            "h2",
            "reqwest",
            "tower",
            "opentelemetry",
            "tracing_opentelemetry",
        ]
        .iter()
        .any(|prefix| target.starts_with(prefix))
    });
    let spans = tracing_opentelemetry::layer()
        .with_tracer(providers.tracer.tracer(service))
        .with_filter(level().and(not_exporter.clone()));
    let logs =
        OpenTelemetryTracingBridge::new(&providers.logger).with_filter(level().and(not_exporter));

    tracing_subscriber::registry()
        .with(stderr.with_filter(level()))
        .with(spans)
        .with(logs)
        .init();
    Guard {
        tracer: Some(providers.tracer),
        logger: Some(providers.logger),
        meter: Some(providers.meter),
    }
}

/// Create an instrument factory for this program's metrics.
#[must_use]
pub fn meter(name: &'static str) -> opentelemetry::metrics::Meter {
    global::meter(name)
}

/// The W3C `traceparent` of the current span, if it is being exported.
///
/// Send it with a request so the receiving program can continue the trace.
#[must_use]
pub fn current_traceparent() -> Option<String> {
    struct Carrier(HashMap<String, String>);
    impl Injector for Carrier {
        fn set(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
    }
    let mut carrier = Carrier(HashMap::new());
    TraceContextPropagator::new().inject_context(&Span::current().context(), &mut carrier);
    carrier.0.remove("traceparent")
}

/// Make `span` a child of the trace identified by `traceparent`.
///
/// Ignores a missing or malformed value, so older clients keep working.
pub fn set_parent(span: &Span, traceparent: Option<&str>) {
    struct Carrier<'a>(&'a str);
    impl Extractor for Carrier<'_> {
        fn get(&self, key: &str) -> Option<&str> {
            (key == "traceparent").then_some(self.0)
        }
        fn keys(&self) -> Vec<&str> {
            vec!["traceparent"]
        }
    }
    let Some(value) = traceparent else { return };
    let context = TraceContextPropagator::new()
        .extract_with_context(&opentelemetry::Context::new(), &Carrier(value));
    let _ = span.set_parent(context);
}
