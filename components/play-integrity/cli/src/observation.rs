// SPDX-License-Identifier: GPL-3.0-only
//! Bind startup readbacks to a live process and distinguish old revisions from missing evidence.
use crate::{Engine, command, files};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    process::Command,
    time::{Duration, Instant},
};

pub const TARGETS: [&str; 2] = ["com.google.android.gms.unstable", "com.android.vending"];
const DIAGNOSTIC_PROPERTIES: [&str; 4] = [
    "ro.product.first_api_level",
    "ro.build.version.sdk",
    "ro.build.version.security_patch",
    "ro.build.fingerprint",
];

struct Process {
    name: &'static str,
    start: String,
}

fn start_token(stat: &str) -> Option<&str> {
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)
        .filter(|start| start.parse::<u64>().is_ok())
}

fn target_name(directory: &std::path::Path) -> io::Result<Option<&'static str>> {
    let mut cmdline = Vec::new();
    File::open(directory.join("cmdline"))?
        .take(256)
        .read_to_end(&mut cmdline)?;
    let argv0 = cmdline
        .iter()
        .position(|byte| *byte == 0)
        .map(|end| &cmdline[..end]);
    Ok(TARGETS
        .into_iter()
        .find(|name| argv0 == Some(name.as_bytes())))
}

fn discover(engine: &Engine) -> (BTreeMap<u32, Process>, bool) {
    let mut live = BTreeMap::new();
    let Ok(entries) = fs::read_dir(engine.device("/proc")) else {
        return (live, false);
    };
    let deadline = Instant::now() + Duration::from_millis(300);
    let mut complete = true;
    for (index, entry) in entries.enumerate() {
        if index >= 8192 || Instant::now() >= deadline {
            complete = false;
            break;
        }
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
            .filter(|pid| *pid != 0 && *pid <= i32::MAX as u32)
        else {
            continue;
        };
        let directory = entry.path();
        let name = match target_name(&directory) {
            Ok(Some(name)) => name,
            Ok(None) => continue,
            Err(error) => {
                complete &= error.kind() == io::ErrorKind::NotFound;
                continue;
            }
        };
        let stat_path = directory.join("stat");
        let Ok(stat) = files::read(&stat_path) else {
            complete = false;
            continue;
        };
        let Some(start) = start_token(&stat) else {
            complete = false;
            continue;
        };
        // A disappearing target or reused PID must not inherit the old process identity.
        if !matches!(target_name(&directory), Ok(Some(current)) if current == name)
            || files::read(&stat_path)
                .ok()
                .as_deref()
                .and_then(start_token)
                != Some(start)
        {
            complete = false;
            continue;
        }
        live.insert(
            pid,
            Process {
                name,
                start: start.to_owned(),
            },
        );
    }
    (live, complete)
}

fn parse(raw: &[u8], boot: &str, pid: u32, process: &Process) -> Option<Value> {
    let mut result = None;
    for line in raw
        .split(|byte| *byte == b'\n')
        .filter(|line| line.len() < 3600)
    {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        // logcat brief includes the logging PID, independent of the JSON payload.
        let Some((sender, payload)) = line
            .strip_prefix("I/PIF/Observation(")
            .and_then(|line| line.split_once("): "))
        else {
            continue;
        };
        if sender.trim().parse::<u32>() != Ok(pid) {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        if value["pid"] != pid
            || value["process"] != process.name
            || value["start"] != process.start
            || value["boot_id"] != boot
            || !value["revision"].as_str().is_some_and(|rev| {
                rev.len() == 64 && rev.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            || !value["property_hook"].is_boolean()
            || value.get("observed_at").is_some_and(|v| !v.is_u64())
            || value
                .get("first_api_direct")
                .is_some_and(|v| !v.is_string() || v.as_str().is_some_and(|s| s.len() > 92))
        {
            continue;
        }
        match (
            value.get("private_requested"),
            value.get("private_matching"),
        ) {
            (None, None) => {}
            (Some(requested), Some(matching))
                if requested
                    .as_u64()
                    .zip(matching.as_u64())
                    .is_some_and(|(n, m)| {
                        m <= n && n <= 1024 && (n == 0 || value["property_hook"] == false)
                    }) => {}
            _ => continue,
        }
        if !["build", "properties"].iter().all(|key| {
            value[key].as_object().is_some_and(|m| {
                m.len() <= 16
                    && m.values()
                        .all(|v| v.as_str().is_some_and(|s| s.len() <= 256))
            })
        }) {
            continue;
        }
        if value.get("planned").is_some_and(|plan| {
            !plan.as_object().is_some_and(|plan| {
                plan.iter().all(|(key, value)| {
                    [
                        "SDK_INT",
                        "DEVICE_INITIAL_SDK_INT",
                        "FINGERPRINT",
                        "SECURITY_PATCH",
                        "sdk_ceiling",
                    ]
                    .into_iter()
                    .chain(DIAGNOSTIC_PROPERTIES)
                    .any(|allowed| allowed == key)
                        && value.as_str().is_some_and(|value| value.len() <= 256)
                })
            })
        }) {
            continue;
        }
        if value.get("property_path").is_some_and(|path| {
            !matches!(
                path.as_str(),
                Some("disabled" | "private" | "callback" | "no_rules" | "unavailable")
            )
        }) || value.get("direct_properties").is_some_and(|properties| {
            !properties.as_object().is_some_and(|properties| {
                properties.iter().all(|(key, value)| {
                    DIAGNOSTIC_PROPERTIES.contains(&key.as_str())
                        && value
                            .as_str()
                            .is_some_and(|value| !value.is_empty() && value.len() < 92)
                })
            })
        }) || value.get("long_properties").is_some_and(|keys| {
            !keys.as_array().is_some_and(|keys| {
                keys.len() <= DIAGNOSTIC_PROPERTIES.len()
                    && keys.iter().all(|key| {
                        key.as_str()
                            .is_some_and(|key| DIAGNOSTIC_PROPERTIES.contains(&key))
                    })
            })
        }) {
            continue;
        }
        result = Some(value);
    }
    result
}

fn summarize(
    live: &BTreeMap<u32, Process>,
    complete: bool,
    observed: &BTreeMap<u32, Value>,
    revision: &str,
    read_error: Option<&str>,
) -> Value {
    let mut targets = Vec::new();
    let mut processes = Vec::new();
    for name in TARGETS {
        let mut found = false;
        for (pid, process) in live.iter().filter(|(_, process)| process.name == name) {
            found = true;
            let (state, observed_revision) = match observed.get(pid) {
                Some(snapshot) if snapshot["revision"] == revision => {
                    processes.push(snapshot);
                    ("current", Some(&snapshot["revision"]))
                }
                Some(snapshot) => ("stale_revision", Some(&snapshot["revision"])),
                None => ("running_unobserved", None),
            };
            targets.push(json!({"process":process.name,"pid":pid,"state":state,"revision":observed_revision}));
        }
        if !found {
            targets.push(json!({"process":name,"pid":null,"state":if complete {"not_running"} else {"unknown"},"revision":null}));
        }
    }
    json!({"processes":processes,"targets":targets,"read_error":read_error})
}

pub fn read(engine: &Engine, revision: &str) -> Value {
    if engine.sysroot != std::path::Path::new("/") {
        return summarize(&BTreeMap::new(), false, &BTreeMap::new(), revision, None);
    }
    let (live, complete) = discover(engine);
    if live.is_empty() {
        return summarize(&live, complete, &BTreeMap::new(), revision, None);
    }
    let boot = files::read(&engine.device("/proc/sys/kernel/random/boot_id")).unwrap_or_default();
    let boot = boot.trim();
    if boot.is_empty() {
        return summarize(
            &live,
            complete,
            &BTreeMap::new(),
            revision,
            Some("runtime_observation_unavailable"),
        );
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut read_error = None;
    let mut observed = BTreeMap::new();
    for (&pid, process) in &live {
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            read_error = Some("runtime_observation_unavailable");
            break;
        }
        // Apply the PID filter in logd so older instances cannot fill the output budget.
        let output = command::run(
            Command::new("logcat").args([
                "-d",
                "-b",
                "main",
                "-v",
                "brief",
                &format!("--pid={pid}"),
                "-s",
                "PIF/Observation:I",
                "*:S",
            ]),
            timeout,
        );
        match output {
            Ok(output) if output.status.success() => {
                if let Some(snapshot) = parse(&output.stdout, boot, pid, process) {
                    observed.insert(pid, snapshot);
                }
            }
            _ => read_error = Some("runtime_observation_unavailable"),
        }
    }
    // A target can exit, start, or reuse a PID while its logs are being read.
    let (live, complete) = discover(engine);
    observed.retain(|pid, snapshot| {
        live.get(pid).is_some_and(|process| {
            snapshot["start"] == process.start && snapshot["process"] == process.name
        })
    });
    summarize(&live, complete, &observed, revision, read_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_stale_current_and_missing_readbacks_by_live_pid() {
        let root = tempfile::tempdir().unwrap();
        let e = Engine {
            data: root.path().join("data"),
            module: root.path().join("module"),
            sysroot: root.path().join("sys"),
        };
        for pid in [42, 43, 44] {
            let stat = format!("{pid} (a process) S {} 123", vec!["0"; 18].join(" "));
            files::atomic(&e.device(&format!("/proc/{pid}/stat")), stat.as_bytes()).unwrap();
            files::atomic(
                &e.device(&format!("/proc/{pid}/cmdline")),
                b"com.android.vending\0",
            )
            .unwrap();
        }
        let (live, complete) = discover(&e);
        assert!(complete);
        let current = "a".repeat(64);
        let stale = "b".repeat(64);
        let observation = |pid, revision: &str, boot: &str, start: &str| {
            json!({"pid":pid,"process":"com.android.vending","boot_id":boot,"revision":revision,
                   "start":start,"build":{},"properties":{},"property_hook":false})
        };
        let log = format!(
            "I/PIF/Observation(   42): {}\nI/PIF/Observation(   43): {}\nI/PIF/Observation(   99): {}\nI/PIF/Observation(   44): {}\nI/PIF/Observation(   44): {}",
            observation(42, &current, "boot", "123"),
            observation(43, &stale, "boot", "123"),
            observation(44, &current, "boot", "123"),
            observation(44, &current, "old-boot", "123"),
            observation(44, &current, "boot", "reused-pid"),
        );
        let observed = live
            .iter()
            .filter_map(|(&pid, process)| {
                parse(log.as_bytes(), "boot", pid, process).map(|value| (pid, value))
            })
            .collect();
        let result = summarize(&live, complete, &observed, &current, None);
        assert_eq!(result["processes"].as_array().unwrap().len(), 1);
        assert_eq!(result["targets"][0]["state"], "not_running");
        assert_eq!(result["targets"][1]["state"], "current");
        assert_eq!(result["targets"][2]["state"], "stale_revision");
        assert_eq!(result["targets"][3]["state"], "running_unobserved");
    }

    #[test]
    fn invalid_utf8_does_not_change_values_or_discard_other_entries() {
        let process = Process {
            name: TARGETS[0],
            start: "123".into(),
        };
        let value = json!({"pid":42,"process":process.name,"boot_id":"boot",
            "revision":"a".repeat(64),"start":"123","build":{"MODEL":"original"},
            "properties":{},"property_hook":false});
        let valid = format!("I/PIF/Observation(   42): {value}\n");
        let mut logs = valid.as_bytes().to_vec();
        let invalid = valid.replace("original", "replacement");
        let offset = invalid.find("replacement").unwrap();
        let mut invalid = invalid.into_bytes();
        invalid[offset] = 0xff;
        logs.extend(invalid);
        assert_eq!(parse(&logs, "boot", 42, &process), Some(value));
    }
}
