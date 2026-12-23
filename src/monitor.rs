use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

pub const MAX_PROCESSES: usize = 30;

#[derive(Debug, Clone, Serialize)]
pub struct CpuSnapshot {
    pub usage: f64,
    pub cores: Vec<f64>,
    pub load: [f64; 3],
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemorySnapshot {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskSnapshot {
    pub mount: String,
    pub device: String,
    pub fstype: String,
    pub total: u64,
    pub used: u64,
    pub avail: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetSnapshot {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_rate: f64,
    pub tx_rate: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub user: String,
    pub cpu: f64,
    pub mem: f64,
    pub rss: u64,
    pub command: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorSnapshot {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub timestamp: i64,
    pub hostname: String,
    pub os: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub cpu: CpuSnapshot,
    pub memory: MemorySnapshot,
    pub disks: Vec<DiskSnapshot>,
    pub net: Vec<NetSnapshot>,
    pub processes: Vec<ProcessSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InfoNotice {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub message: String,
}

impl InfoNotice {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: "info",
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorNotice {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub error: String,
}

impl ErrorNotice {
    pub fn new(error: impl Into<String>) -> Self {
        Self {
            kind: "error",
            error: error.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum MonitorMessage {
    Snapshot(MonitorSnapshot),
    Info(InfoNotice),
    Error(ErrorNotice),
}

pub fn build_collect_command() -> String {
    let cmds: [(&str, &str); 11] = [
        ("STAT", "cat /proc/stat 2>/dev/null"),
        ("MEMINFO", "cat /proc/meminfo 2>/dev/null"),
        ("LOADAVG", "cat /proc/loadavg 2>/dev/null"),
        ("NETDEV", "cat /proc/net/dev 2>/dev/null"),
        ("UPTIME", "cat /proc/uptime 2>/dev/null"),
        ("CPUINFO", "grep -m1 'model name' /proc/cpuinfo 2>/dev/null"),
        (
            "DF",
            "(df -PkT -x tmpfs -x devtmpfs 2>/dev/null || df -PkT 2>/dev/null)",
        ),
        (
            "PS",
            "ps -eo pid,user,pcpu,pmem,rss,args --sort=-pcpu 2>/dev/null | head -n 31",
        ),
        ("UNAME", "uname -r 2>/dev/null"),
        ("OSRELEASE", "cat /etc/os-release 2>/dev/null"),
        ("HOSTNAME", "hostname 2>/dev/null"),
    ];

    let mut cmd = String::from("export LC_ALL=C; ");
    for (name, shell) in cmds {
        cmd.push_str("echo '###WT_");
        cmd.push_str(name);
        cmd.push_str("###'; ");
        cmd.push_str(shell);
        cmd.push_str("; ");
    }
    cmd.push_str("echo '###WT_END###'");
    cmd
}

pub fn parse_sections(output: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut current: Option<String> = None;
    let mut buf = String::new();

    for line in output.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(name) = trimmed
            .trim()
            .strip_prefix("###WT_")
            .and_then(|s| s.strip_suffix("###"))
        {
            if let Some(key) = current.take() {
                map.insert(key, std::mem::take(&mut buf));
            }
            current = Some(name.to_string());
        } else if current.is_some() {
            buf.push_str(trimmed);
            buf.push('\n');
        }
    }
    if let Some(key) = current.take() {
        map.insert(key, buf);
    }
    map
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CpuSample {
    pub total: u64,
    pub idle: u64,
    pub cores: Vec<(u64, u64)>,
}

pub fn parse_cpu_times(stat: &str) -> Option<CpuSample> {
    let mut agg: Option<(u64, u64)> = None;
    let mut cores = Vec::new();

    for line in stat.lines() {
        let mut it = line.split_whitespace();
        let Some(label) = it.next() else { continue };
        if !label.starts_with("cpu") {
            continue;
        }
        let nums: Vec<u64> = it.take(8).filter_map(|v| v.parse::<u64>().ok()).collect();
        if nums.len() < 4 {
            continue;
        }
        let total: u64 = nums.iter().sum();
        let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);

        if label == "cpu" {
            agg = Some((total, idle));
        } else if label[3..].chars().all(|c| c.is_ascii_digit()) {
            cores.push((total, idle));
        }
    }

    let (total, idle) = agg?;
    Some(CpuSample { total, idle, cores })
}

pub fn cpu_usage_delta(prev: (u64, u64), cur: (u64, u64)) -> f64 {
    let dt = cur.0.saturating_sub(prev.0);
    let di = cur.1.saturating_sub(prev.1);
    if dt == 0 {
        return 0.0;
    }
    let busy = dt.saturating_sub(di.min(dt)) as f64;
    round1((busy / dt as f64) * 100.0).clamp(0.0, 100.0)
}

pub fn parse_meminfo(text: &str) -> MemorySnapshot {
    let mut vals: HashMap<String, u64> = HashMap::new();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kb = rest
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        vals.insert(key.trim().to_string(), kb);
    }

    let total_kb = vals.get("MemTotal").copied().unwrap_or(0);
    let available_kb = match vals.get("MemAvailable").copied() {
        Some(v) => v,
        None => {
            vals.get("MemFree").copied().unwrap_or(0)
                + vals.get("Buffers").copied().unwrap_or(0)
                + vals.get("Cached").copied().unwrap_or(0)
        }
    };
    let swap_total_kb = vals.get("SwapTotal").copied().unwrap_or(0);
    let swap_free_kb = vals.get("SwapFree").copied().unwrap_or(0);

    MemorySnapshot {
        total: total_kb * 1024,
        used: total_kb.saturating_sub(available_kb) * 1024,
        available: available_kb * 1024,
        swap_total: swap_total_kb * 1024,
        swap_used: swap_total_kb.saturating_sub(swap_free_kb) * 1024,
    }
}

pub fn parse_loadavg(text: &str) -> [f64; 3] {
    let vals: Vec<f64> = text
        .split_whitespace()
        .take(3)
        .filter_map(|v| v.parse::<f64>().ok())
        .collect();
    [
        vals.first().copied().unwrap_or(0.0),
        vals.get(1).copied().unwrap_or(0.0),
        vals.get(2).copied().unwrap_or(0.0),
    ]
}

pub fn parse_netdev(text: &str) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    for line in text.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let name = iface.trim();
        if name.is_empty() {
            continue;
        }
        let nums: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if nums.len() < 9 {
            continue;
        }
        out.push((name.to_string(), nums[0], nums[8]));
    }
    out
}

pub fn parse_df(text: &str) -> Vec<DiskSnapshot> {
    let mut out = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 6 {
            continue;
        }
        if idx == 0 && parts[0].eq_ignore_ascii_case("filesystem") {
            continue;
        }
        if parts[0].eq_ignore_ascii_case("filesystem") {
            continue;
        }

        // `df -PkT`: Filesystem Type 1024-blocks Used Available Capacity Mounted on
        // Fallback (no -T): Filesystem 1024-blocks Used Available Capacity Mounted on
        let has_type = parts.get(1).and_then(|v| v.parse::<u64>().ok()).is_none()
            && parts.get(2).and_then(|v| v.parse::<u64>().ok()).is_some();

        let (fstype, offset) = if has_type {
            (parts[1].to_string(), 1usize)
        } else {
            ("unknown".to_string(), 0usize)
        };

        if parts.len() < offset + 6 {
            continue;
        }
        let (Ok(total_kb), Ok(used_kb), Ok(avail_kb)) = (
            parts[offset + 1].parse::<u64>(),
            parts[offset + 2].parse::<u64>(),
            parts[offset + 3].parse::<u64>(),
        ) else {
            continue;
        };

        let mount = parts[offset + 5..].join(" ");
        out.push(DiskSnapshot {
            mount,
            device: parts[0].to_string(),
            fstype,
            total: total_kb * 1024,
            used: used_kb * 1024,
            avail: avail_kb * 1024,
        });
    }
    out
}

pub fn parse_ps(text: &str) -> Vec<ProcessSnapshot> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(pid_raw) = parts.next() else { continue };
        let Ok(pid) = pid_raw.parse::<u32>() else {
            continue;
        };
        let Some(user) = parts.next() else { continue };
        let Some(cpu) = parts.next().and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let Some(mem) = parts.next().and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let Some(rss) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        let command = parts.collect::<Vec<_>>().join(" ");
        if command.is_empty() {
            continue;
        }
        // 过滤监控采集命令自身（shell 脚本 / ps / head），避免污染进程列表
        if command.contains("###WT_")
            || command.starts_with("ps -eo pid,user,pcpu,pmem,rss,args")
            || command == "ps"
            || command == "head -n 31"
        {
            continue;
        }
        out.push(ProcessSnapshot {
            pid,
            user: user.to_string(),
            cpu,
            mem,
            rss,
            command,
        });
        if out.len() >= MAX_PROCESSES {
            break;
        }
    }
    out
}

fn parse_cpu_model(text: &str) -> String {
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("model name") {
                return value.trim().to_string();
            }
        }
    }
    String::new()
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_string()
}

fn parse_os_release(text: &str) -> String {
    let mut pretty: Option<String> = None;
    let mut name: Option<String> = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            pretty = Some(unquote(v));
        } else if let Some(v) = line.strip_prefix("NAME=") {
            name = Some(unquote(v));
        }
    }
    pretty
        .filter(|s| !s.is_empty())
        .or(name)
        .unwrap_or_default()
}

fn parse_uptime(text: &str) -> u64 {
    text.split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

fn parse_hostname(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string()
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Default)]
pub struct MonitorState {
    prev_cpu: Option<CpuSample>,
    prev_net: Option<(HashMap<String, (u64, u64)>, Instant)>,
}

impl MonitorState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn build_snapshot(&mut self, output: &str, now: Instant) -> Result<MonitorSnapshot, String> {
        let sections = parse_sections(output);

        let stat = sections.get("STAT").map(String::as_str).unwrap_or("");
        let Some(cur_cpu) = parse_cpu_times(stat) else {
            return Err("无法读取 /proc/stat，目标主机可能不是 Linux 系统".to_string());
        };

        let usage = match &self.prev_cpu {
            Some(prev) => cpu_usage_delta((prev.total, prev.idle), (cur_cpu.total, cur_cpu.idle)),
            None => 0.0,
        };
        let cores: Vec<f64> = match &self.prev_cpu {
            Some(prev) => cur_cpu
                .cores
                .iter()
                .enumerate()
                .map(|(i, &(total, idle))| match prev.cores.get(i) {
                    Some(&(pt, pi)) => cpu_usage_delta((pt, pi), (total, idle)),
                    None => 0.0,
                })
                .collect(),
            None => vec![0.0; cur_cpu.cores.len()],
        };
        self.prev_cpu = Some(cur_cpu);

        let load = parse_loadavg(sections.get("LOADAVG").map(String::as_str).unwrap_or(""));
        let model = parse_cpu_model(sections.get("CPUINFO").map(String::as_str).unwrap_or(""));

        let memory = parse_meminfo(sections.get("MEMINFO").map(String::as_str).unwrap_or(""));

        let raw_net = parse_netdev(sections.get("NETDEV").map(String::as_str).unwrap_or(""));
        let net: Vec<NetSnapshot> = match &self.prev_net {
            Some((prev, prev_at)) => {
                let dt = now.saturating_duration_since(*prev_at).as_secs_f64();
                raw_net
                    .iter()
                    .map(|(name, rx, tx)| {
                        let (prev_rx, prev_tx) = prev.get(name).copied().unwrap_or((*rx, *tx));
                        let (rx_rate, tx_rate) = if dt > 0.0 {
                            (
                                rx.saturating_sub(prev_rx) as f64 / dt,
                                tx.saturating_sub(prev_tx) as f64 / dt,
                            )
                        } else {
                            (0.0, 0.0)
                        };
                        NetSnapshot {
                            name: name.clone(),
                            rx_bytes: *rx,
                            tx_bytes: *tx,
                            rx_rate: round1(rx_rate),
                            tx_rate: round1(tx_rate),
                        }
                    })
                    .collect()
            }
            None => raw_net
                .iter()
                .map(|(name, rx, tx)| NetSnapshot {
                    name: name.clone(),
                    rx_bytes: *rx,
                    tx_bytes: *tx,
                    rx_rate: 0.0,
                    tx_rate: 0.0,
                })
                .collect(),
        };
        let prev_map: HashMap<String, (u64, u64)> = raw_net
            .iter()
            .map(|(name, rx, tx)| (name.clone(), (*rx, *tx)))
            .collect();
        self.prev_net = Some((prev_map, now));

        let disks = parse_df(sections.get("DF").map(String::as_str).unwrap_or(""));
        let processes = parse_ps(sections.get("PS").map(String::as_str).unwrap_or(""));
        let kernel = sections
            .get("UNAME")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let os = parse_os_release(sections.get("OSRELEASE").map(String::as_str).unwrap_or(""));
        let hostname = parse_hostname(sections.get("HOSTNAME").map(String::as_str).unwrap_or(""));
        let uptime_secs = parse_uptime(sections.get("UPTIME").map(String::as_str).unwrap_or(""));

        Ok(MonitorSnapshot {
            msg_type: "snapshot".to_string(),
            timestamp: now_millis(),
            hostname,
            os,
            kernel,
            uptime_secs,
            cpu: CpuSnapshot {
                usage,
                cores,
                load,
                model,
            },
            memory,
            disks,
            net,
            processes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const FIXTURE_STAT: &str = "\
cpu  100 0 50 850 0 0 0 0 0 0
cpu0 60 0 30 410 0 0 0 0 0 0
cpu1 40 0 20 440 0 0 0 0 0 0
intr 12345
ctxt 6789
";

    const FIXTURE_STAT_2: &str = "\
cpu  140 0 60 1000 0 0 0 0 0 0
cpu0 80 0 35 485 0 0 0 0 0 0
cpu1 60 0 25 515 0 0 0 0 0 0
";

    const FIXTURE_MEMINFO: &str = "\
MemTotal:       16384000 kB
MemFree:         1000000 kB
MemAvailable:    7812500 kB
Buffers:          100000 kB
Cached:          2000000 kB
SwapTotal:       2097152 kB
SwapFree:        1048576 kB
";

    const FIXTURE_LOADAVG: &str = "0.18 0.22 0.19 1/234 5678\n";

    const FIXTURE_NETDEV: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0
  eth0: 100000 100 0 0 0 0 0 0 50000 50 0 0 0 0 0 0
";

    const FIXTURE_NETDEV_2: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0
  eth0: 102000 110 0 0 0 0 0 0 51000 55 0 0 0 0 0 0
";

    const FIXTURE_DF: &str = "\
Filesystem     Type 1024-blocks     Used Available Capacity Mounted on
/dev/sda1      ext4    50000000 20000000  30000000      40% /
tmpfs          tmpfs    1000000        0   1000000       0% /run
";

    const FIXTURE_PS: &str = "\
    PID USER      %CPU %MEM   RSS COMMAND
      1 root       0.5  1.2 123456 /sbin/init splash
   4321 www-data   12.3  5.4 654321 nginx: worker process
";

    const FIXTURE_CPUINFO: &str = "model name\t: Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz\n";

    const FIXTURE_OS_RELEASE: &str = "\
PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"
NAME=\"Debian GNU/Linux\"
VERSION_ID=\"12\"
";

    fn fixture_output(stat: &str, netdev: &str) -> String {
        format!(
            "###WT_STAT###\n{stat}###WT_MEMINFO###\n{FIXTURE_MEMINFO}###WT_LOADAVG###\n{FIXTURE_LOADAVG}###WT_NETDEV###\n{netdev}###WT_UPTIME###\n123456.78 987654.32\n###WT_CPUINFO###\n{FIXTURE_CPUINFO}###WT_DF###\n{FIXTURE_DF}###WT_PS###\n{FIXTURE_PS}###WT_UNAME###\n6.1.0-18-amd64\n###WT_OSRELEASE###\n{FIXTURE_OS_RELEASE}###WT_HOSTNAME###\nprod-web-01\n###WT_END###\n"
        )
    }

    #[test]
    fn parses_cpu_times_and_delta_usage() {
        let first = parse_cpu_times(FIXTURE_STAT).unwrap();
        assert_eq!(first.total, 1000);
        assert_eq!(first.idle, 850);
        assert_eq!(first.cores, vec![(500, 410), (500, 440)]);

        let second = parse_cpu_times(FIXTURE_STAT_2).unwrap();
        assert_eq!(second.total, 1200);
        assert_eq!(second.idle, 1000);

        let usage = cpu_usage_delta((first.total, first.idle), (second.total, second.idle));
        // busy = (1200-1000) - (1000-850) = 50; 50/200*100 = 25.0
        assert!((usage - 25.0).abs() < 0.001);

        let core0 = cpu_usage_delta(first.cores[0], second.cores[0]);
        // dt=100, didle=75 => 25%
        assert!((core0 - 25.0).abs() < 0.001);
        let core1 = cpu_usage_delta(first.cores[1], second.cores[1]);
        // dt=100, didle=75 => 25%
        assert!((core1 - 25.0).abs() < 0.001);

        assert_eq!(cpu_usage_delta((10, 5), (10, 5)), 0.0);
    }

    #[test]
    fn parses_meminfo_in_bytes() {
        let mem = parse_meminfo(FIXTURE_MEMINFO);
        assert_eq!(mem.total, 16_384_000 * 1024);
        assert_eq!(mem.available, 7_812_500 * 1024);
        assert_eq!(mem.used, (16_384_000 - 7_812_500) * 1024);
        assert_eq!(mem.swap_total, 2_097_152 * 1024);
        assert_eq!(mem.swap_used, 1_048_576 * 1024);
    }

    #[test]
    fn parses_loadavg() {
        assert_eq!(parse_loadavg(FIXTURE_LOADAVG), [0.18, 0.22, 0.19]);
        assert_eq!(parse_loadavg(""), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn parses_netdev_and_rates() {
        let first = parse_netdev(FIXTURE_NETDEV);
        assert_eq!(
            first,
            vec![
                ("lo".to_string(), 1000, 1000),
                ("eth0".to_string(), 100000, 50000),
            ]
        );

        let second = parse_netdev(FIXTURE_NETDEV_2);
        // 2000 bytes rx / 2s = 1000 B/s, 1000 bytes tx / 2s = 500 B/s
        let dt = 2.0;
        let rx_rate = (second[1].1 - first[1].1) as f64 / dt;
        let tx_rate = (second[1].2 - first[1].2) as f64 / dt;
        assert!((rx_rate - 1000.0).abs() < 0.001);
        assert!((tx_rate - 500.0).abs() < 0.001);
    }

    #[test]
    fn parses_df_with_and_without_type_column() {
        let disks = parse_df(FIXTURE_DF);
        assert_eq!(disks.len(), 2);
        assert_eq!(disks[0].device, "/dev/sda1");
        assert_eq!(disks[0].fstype, "ext4");
        assert_eq!(disks[0].mount, "/");
        assert_eq!(disks[0].total, 50_000_000 * 1024);
        assert_eq!(disks[0].used, 20_000_000 * 1024);
        assert_eq!(disks[0].avail, 30_000_000 * 1024);

        let fallback = "\
Filesystem 1024-blocks Used Available Capacity Mounted on
/dev/vda1 1000 400 600 40% /data
";
        let disks2 = parse_df(fallback);
        assert_eq!(disks2.len(), 1);
        assert_eq!(disks2[0].fstype, "unknown");
        assert_eq!(disks2[0].mount, "/data");
        assert_eq!(disks2[0].total, 1000 * 1024);
    }

    #[test]
    fn parses_ps() {
        let procs = parse_ps(FIXTURE_PS);
        assert_eq!(procs.len(), 2);
        assert_eq!(procs[0].pid, 1);
        assert_eq!(procs[0].user, "root");
        assert_eq!(procs[0].command, "/sbin/init splash");
        assert_eq!(procs[1].pid, 4321);
        assert_eq!(procs[1].cpu, 12.3);
        assert_eq!(procs[1].rss, 654321);
    }

    #[test]
    fn builds_snapshot_with_first_tick_zero_rates_then_deltas() {
        let mut mon = MonitorState::new();
        let t0 = Instant::now();
        let first = mon
            .build_snapshot(&fixture_output(FIXTURE_STAT, FIXTURE_NETDEV), t0)
            .unwrap();

        assert_eq!(first.msg_type, "snapshot");
        assert_eq!(first.hostname, "prod-web-01");
        assert_eq!(first.os, "Debian GNU/Linux 12 (bookworm)");
        assert_eq!(first.kernel, "6.1.0-18-amd64");
        assert_eq!(first.uptime_secs, 123456);
        assert_eq!(first.cpu.usage, 0.0);
        assert_eq!(first.cpu.cores, vec![0.0, 0.0]);
        assert_eq!(first.cpu.load, [0.18, 0.22, 0.19]);
        assert_eq!(
            first.cpu.model,
            "Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz"
        );
        assert_eq!(first.disks.len(), 2);
        assert_eq!(first.processes.len(), 2);
        assert_eq!(first.net.len(), 2);
        assert_eq!(first.net[1].rx_rate, 0.0);
        assert_eq!(first.net[1].tx_rate, 0.0);

        let t1 = t0 + Duration::from_secs(2);
        let second = mon
            .build_snapshot(&fixture_output(FIXTURE_STAT_2, FIXTURE_NETDEV_2), t1)
            .unwrap();
        assert!((second.cpu.usage - 25.0).abs() < 0.001);
        assert_eq!(second.cpu.cores, vec![25.0, 25.0]);
        assert_eq!(second.net[1].rx_rate, 1000.0);
        assert_eq!(second.net[1].tx_rate, 500.0);

        let json = serde_json::to_value(MonitorMessage::Snapshot(second)).unwrap();
        assert_eq!(json["type"], "snapshot");
        assert!(json["timestamp"].as_i64().unwrap() > 0);
        assert_eq!(json["memory"]["total"], (16_384_000u64 * 1024));
        assert_eq!(json["processes"][0]["pid"], 1);
        assert_eq!(json["cpu"]["load"][1], 0.22);
    }

    #[test]
    fn non_linux_output_returns_error() {
        let mut mon = MonitorState::new();
        let out = "###WT_STAT###\n###WT_HOSTNAME###\nmy-windows-box\n###WT_END###\n";
        let err = mon.build_snapshot(out, Instant::now()).unwrap_err();
        assert!(err.contains("Linux") || err.contains("/proc/stat"));
    }

    #[test]
    fn notices_serialize_with_type_tags() {
        let info = serde_json::to_value(MonitorMessage::Info(InfoNotice::new("ok"))).unwrap();
        assert_eq!(info["type"], "info");
        assert_eq!(info["message"], "ok");
        let err = serde_json::to_value(MonitorMessage::Error(ErrorNotice::new("boom"))).unwrap();
        assert_eq!(err["type"], "error");
        assert_eq!(err["error"], "boom");
    }
}
