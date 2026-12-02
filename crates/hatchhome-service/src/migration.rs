use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, str::FromStr};
use zigbee_host::{Device, NetworkSettings, store};
use zigbee_primitives::{ExtPanId, Ieee, Key};
use zigbee_zdo::SimpleDescriptor;

pub fn open_db(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("opening existing Zigbee database")
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .with_context(|| format!("backup missing {key}"))
}

pub fn network_settings(db: &Connection) -> Result<NetworkSettings> {
    let backup: String = db
        .query_row(
            "SELECT backup_json FROM network_backups_v17 ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .context("no Zigbee network backup found")?;
    let data: Value = serde_json::from_str(&backup)?;
    let network = field(&data, "network_info")?;
    let string = |key| -> Result<&str> {
        field(network, key)?
            .as_str()
            .with_context(|| format!("invalid backup field {key}"))
    };
    let channel = u8::try_from(
        field(network, "channel")?
            .as_u64()
            .context("invalid channel")?,
    )?;
    if !(11..=26).contains(&channel) {
        bail!("invalid backup channel");
    }
    let key = field(field(network, "network_key")?, "key")?
        .as_str()
        .context("invalid key")?;
    Ok(NetworkSettings {
        channel,
        pan_id: u16::from_str_radix(string("pan_id")?.trim_start_matches("0x"), 16)?,
        extended_pan_id: ExtPanId::from_str(string("extended_pan_id")?)
            .map_err(|e| anyhow::anyhow!("invalid extended PAN: {e}"))?,
        network_key: Key::from_str(key).map_err(|_| anyhow::anyhow!("invalid network key"))?,
        tx_power: None,
    })
}

fn attribute(db: &Connection, addr: &str, id: u16) -> Result<Option<String>> {
    let mut stmt = db.prepare("SELECT value FROM attributes_cache_v17 WHERE ieee=? AND cluster_id=0 AND attr_id=? LIMIT 1")?;
    let mut rows = stmt.query((addr, id))?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    Ok(match row.get_ref(0)? {
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) if !bytes.is_empty() && usize::from(bytes[0]) == bytes.len() - 1 => {
            Some(String::from_utf8_lossy(&bytes[1..]).into_owned())
        }
        _ => None,
    })
}

pub fn migrate_devices(db: &Connection, path: &Path) -> Result<usize> {
    if path.exists() {
        return Ok(store::load(path)?.len());
    }
    let mut devices = BTreeMap::new();
    let mut stmt = db.prepare("SELECT ieee, nwk FROM zigbee_devices_v17")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, u16>(1)?))
    })?;
    for row in rows {
        let (addr, nwk) = row?;
        if nwk == 0 {
            continue;
        }
        let ieee = Ieee::from_str(&addr).map_err(|e| anyhow::anyhow!("invalid IEEE: {e}"))?;
        let mut device = Device::new(ieee, nwk, 0);
        device.manufacturer = attribute(db, &addr, 4)?;
        device.model = attribute(db, &addr, 5)?;
        device.name = db
            .query_row(
                "SELECT name FROM user_device_names WHERE ieee=?",
                [&addr],
                |r| r.get(0),
            )
            .ok();
        let mut endpoints = db
            .prepare("SELECT endpoint_id,profile_id,device_type FROM endpoints_v17 WHERE ieee=?")?;
        for endpoint in endpoints.query_map([&addr], |r| {
            Ok((r.get::<_, u8>(0)?, r.get::<_, u16>(1)?, r.get::<_, u16>(2)?))
        })? {
            let (endpoint, profile_id, device_id) = endpoint?;
            let mut cluster_stmt = db.prepare(
                "SELECT cluster_type,cluster_id FROM clusters_v17 WHERE ieee=? AND endpoint_id=?",
            )?;
            let clusters = cluster_stmt
                .query_map((&addr, endpoint), |r| {
                    Ok((r.get::<_, u8>(0)?, r.get::<_, u16>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            device.endpoints.push(SimpleDescriptor {
                endpoint,
                profile_id,
                device_id,
                device_version: 0,
                input_clusters: clusters
                    .iter()
                    .filter_map(|(kind, id)| (*kind == 0).then_some(*id))
                    .collect(),
                output_clusters: clusters
                    .iter()
                    .filter_map(|(kind, id)| (*kind == 1).then_some(*id))
                    .collect(),
            });
        }
        device.interview.stage = zigbee_host::InterviewStage::Done;
        devices.insert(ieee, device);
    }
    if devices.is_empty() {
        bail!("no paired devices found in database");
    }
    store::write_atomic(path, &store::serialize(&devices))?;
    Ok(devices.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_existing_network_identity() {
        let db = Connection::open_in_memory().unwrap();
        db.execute(
            "CREATE TABLE network_backups_v17 (id INTEGER, backup_json TEXT)",
            [],
        )
        .unwrap();
        let backup = serde_json::json!({"network_info": {"channel":20,"pan_id":"F429","extended_pan_id":"01:02:03:04:05:06:07:08","network_key":{"key":"00:01:02:03:04:05:06:07:08:09:0a:0b:0c:0d:0e:0f"}}});
        db.execute(
            "INSERT INTO network_backups_v17 VALUES (1, ?)",
            [backup.to_string()],
        )
        .unwrap();
        let settings = network_settings(&db).unwrap();
        assert_eq!(settings.channel, 20);
        assert_eq!(settings.pan_id, 0xf429);
        assert_eq!(settings.extended_pan_id.0, 0x0102030405060708);
        assert_eq!(settings.network_key.0[15], 15);
    }
    #[test]
    fn missing_backup_fails_closed() {
        let db = Connection::open_in_memory().unwrap();
        db.execute(
            "CREATE TABLE network_backups_v17 (id INTEGER, backup_json TEXT)",
            [],
        )
        .unwrap();
        assert!(network_settings(&db).is_err());
    }
}
