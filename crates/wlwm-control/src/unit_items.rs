//! Qué opciones tiene cada tipo de unidad, y con qué se elige cada una.
//!
//! Las comunes se ven siempre. Las demás, si el archivo las tiene o si se agregan desde la lista.

use crate::{
    unit_file::{PERCENT, SIZE, TIME},
    worker::Listing,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    System,
    User,
}

impl Scope {
    pub const ALL: [Self; 2] = [Self::System, Self::User];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Service,
    Timer,
    Socket,
    Path,
    Target,
    Mount,
    Automount,
    Swap,
    Slice,
    Scope,
    Device,
}

impl UnitKind {
    pub const ALL: [Self; 11] = [
        Self::Service,
        Self::Timer,
        Self::Socket,
        Self::Path,
        Self::Target,
        Self::Mount,
        Self::Automount,
        Self::Swap,
        Self::Slice,
        Self::Scope,
        Self::Device,
    ];
    /// Los que usa el administrador de un usuario, que no puede montar discos.
    const OF_USER: [Self; 6] = [
        Self::Service,
        Self::Timer,
        Self::Socket,
        Self::Path,
        Self::Target,
        Self::Slice,
    ];

    /// Los que se pueden crear: los alcances y los dispositivos no tienen archivo.
    pub fn creatable(scope: Scope) -> &'static [Self] {
        match scope {
            Scope::System => &Self::ALL[..9],
            Scope::User => &Self::OF_USER,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Service => "service",
            Self::Timer => "timer",
            Self::Socket => "socket",
            Self::Path => "path",
            Self::Target => "target",
            Self::Mount => "mount",
            Self::Automount => "automount",
            Self::Swap => "swap",
            Self::Slice => "slice",
            Self::Scope => "scope",
            Self::Device => "device",
        }
    }

    /// El de una unidad, por cómo termina su nombre.
    pub fn of(name: &str) -> Option<Self> {
        let (_, suffix) = name.rsplit_once('.')?;
        Self::ALL.into_iter().find(|kind| kind.suffix() == suffix)
    }

    /// Nombre del texto, en singular.
    pub fn text(self) -> &'static str {
        match self {
            Self::Service => "unit.service",
            Self::Timer => "unit.timer",
            Self::Socket => "unit.socket",
            Self::Path => "unit.path",
            Self::Target => "unit.target",
            Self::Mount => "unit.mount",
            Self::Automount => "unit.automount",
            Self::Swap => "unit.swap",
            Self::Slice => "unit.slice",
            Self::Scope => "unit.scope",
            Self::Device => "unit.device",
        }
    }

    /// Su sección en el archivo. Un objetivo no tiene una propia.
    pub fn section(self) -> Option<&'static str> {
        Some(match self {
            Self::Service => "Service",
            Self::Timer => "Timer",
            Self::Socket => "Socket",
            Self::Path => "Path",
            Self::Mount => "Mount",
            Self::Automount => "Automount",
            Self::Swap => "Swap",
            Self::Slice => "Slice",
            Self::Target | Self::Scope | Self::Device => return None,
        })
    }

    /// Con qué se inicia una nueva, lo habitual para su tipo.
    pub fn wanted_by(self, scope: Scope) -> Option<&'static str> {
        Some(match (self, scope) {
            (Self::Service, Scope::System) => "multi-user.target",
            (Self::Service, Scope::User) => "default.target",
            (Self::Timer, _) => "timers.target",
            (Self::Socket, _) => "sockets.target",
            (Self::Path, _) => "paths.target",
            (Self::Mount | Self::Automount, _) => "multi-user.target",
            (Self::Swap, _) => "swap.target",
            _ => return None,
        })
    }

    /// De qué opción sale su nombre, si no es libre.
    pub fn named_after(self) -> Option<&'static str> {
        match self {
            Self::Mount | Self::Automount => Some("Where"),
            Self::Swap => Some("What"),
            _ => None,
        }
    }

    /// Alguna de estas tiene que estar.
    pub fn required(self) -> &'static [&'static [&'static str]] {
        match self {
            Self::Service => &[&["ExecStart", "ExecStop", "SuccessAction"]],
            Self::Timer => &[&[
                "OnCalendar",
                "OnBootSec",
                "OnStartupSec",
                "OnActiveSec",
                "OnUnitActiveSec",
                "OnUnitInactiveSec",
                "OnClockChange",
                "OnTimezoneChange",
            ]],
            Self::Socket => &[&[
                "ListenStream",
                "ListenDatagram",
                "ListenSequentialPacket",
                "ListenFIFO",
                "ListenSpecial",
                "ListenNetlink",
                "ListenMessageQueue",
                "ListenUSBFunction",
            ]],
            Self::Path => &[&[
                "PathExists",
                "PathExistsGlob",
                "PathChanged",
                "PathModified",
                "DirectoryNotEmpty",
            ]],
            Self::Mount => &[&["What"], &["Where"]],
            Self::Automount => &[&["Where"]],
            Self::Swap => &[&["What"]],
            _ => &[],
        }
    }
}

/// Un valor posible y el nombre del texto que lo explica, si hace falta.
pub type Choice = (&'static str, &'static str);

#[derive(Debug, Clone, Copy)]
pub enum Input {
    Text,
    /// Solo dígitos.
    Number,
    /// Una ruta, con un botón para buscarla.
    Path(Listing),
    /// Sí o no, y qué pasa si no se elige.
    Switch(bool),
    /// Solo estos valores. El primero es el que vale si no se elige.
    Choice(&'static [Choice]),
    /// Estos valores u otro escrito a mano.
    Suggest(&'static [&'static str]),
    /// Un número y una medida de esta lista.
    Amount(&'static [&'static str]),
    Calendar,
    /// Unidades que se buscan, de estos tipos. Vacío: cualquiera.
    Units(&'static [UnitKind]),
    /// Una sola unidad.
    Unit(&'static [UnitKind]),
    User,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    /// La de su tipo.
    Own,
    Dependencies,
    Install,
}

#[derive(Debug, Clone, Copy)]
pub struct Item {
    pub page: Page,
    pub section: &'static str,
    pub key: &'static str,
    /// Nombre de su texto. Vacío en las que no son comunes: se muestran con el nombre de la opción.
    pub label: &'static str,
    pub input: Input,
    /// Se puede repetir.
    pub many: bool,
}

impl Item {
    /// Se ve aunque el archivo no la tenga.
    pub fn is_common(&self) -> bool {
        !self.label.is_empty()
    }
}

/// Opción, texto, con qué se elige, y si se repite.
type Entry = (&'static str, &'static str, Input, bool);

const FILE: Input = Input::Path(Listing::Everything);
const FOLDER: Input = Input::Path(Listing::Folders);
const SPAN: Input = Input::Amount(TIME);
const BYTES: Input = Input::Amount(SIZE);
const ANY: Input = Input::Units(&[]);
const ON: Input = Input::Switch(true);
const OFF: Input = Input::Switch(false);
const MODE: Input = Input::Suggest(&["0600", "0640", "0644", "0660", "0666", "0700", "0750", "0755"]);

const GENERAL: &[Entry] = &[
    ("Description", "unit.description", Input::Text, false),
    ("Documentation", "unit.documentation", Input::Text, false),
    ("ConditionPathExists", "unit.only_if_exists", FILE, true),
    ("ConditionPathIsDirectory", "", FOLDER, true),
    ("ConditionFileNotEmpty", "", FILE, true),
    ("ConditionFileIsExecutable", "", FILE, true),
    ("ConditionDirectoryNotEmpty", "", FOLDER, true),
    ("ConditionUser", "", Input::User, false),
    ("ConditionGroup", "", Input::Group, false),
    ("ConditionHost", "", Input::Text, false),
    ("ConditionKernelCommandLine", "", Input::Text, true),
    (
        "ConditionVirtualization",
        "",
        Input::Suggest(&["yes", "no", "vm", "container"]),
        false,
    ),
    (
        "ConditionArchitecture",
        "",
        Input::Suggest(&["x86-64", "arm64", "arm", "x86", "riscv64"]),
        false,
    ),
    (
        "ConditionACPower",
        "",
        Input::Choice(&[("", ""), ("yes", ""), ("no", "")]),
        false,
    ),
    (
        "ConditionFirstBoot",
        "",
        Input::Choice(&[("", ""), ("yes", ""), ("no", "")]),
        false,
    ),
    ("AssertPathExists", "", FILE, true),
    ("StartLimitIntervalSec", "", SPAN, false),
    ("StartLimitBurst", "", Input::Number, false),
    ("StartLimitAction", "", ACTION, false),
    ("FailureAction", "", ACTION, false),
    ("SuccessAction", "", ACTION, false),
    ("JobTimeoutSec", "", SPAN, false),
    ("StopWhenUnneeded", "", OFF, false),
    ("RefuseManualStart", "", OFF, false),
    ("RefuseManualStop", "", OFF, false),
    ("AllowIsolate", "", OFF, false),
    ("DefaultDependencies", "", ON, false),
    ("IgnoreOnIsolate", "", OFF, false),
    (
        "CollectMode",
        "",
        Input::Choice(&[("inactive", ""), ("inactive-or-failed", "")]),
        false,
    ),
];

const ACTION: Input = Input::Choice(&[
    ("none", ""),
    ("reboot", ""),
    ("reboot-force", ""),
    ("poweroff", ""),
    ("poweroff-force", ""),
    ("exit", ""),
    ("exit-force", ""),
    ("halt", ""),
    ("kexec", ""),
    ("soft-reboot", ""),
]);

const DEPENDENCIES: &[Entry] = &[
    ("Wants", "unit.wants", ANY, false),
    ("Requires", "unit.requires", ANY, false),
    ("After", "unit.after", ANY, false),
    ("Before", "unit.before", ANY, false),
    ("PartOf", "unit.part_of", ANY, false),
    ("BindsTo", "unit.binds_to", ANY, false),
    ("Conflicts", "unit.conflicts", ANY, false),
    ("OnFailure", "unit.on_failure", ANY, false),
    ("OnSuccess", "", ANY, false),
    ("Requisite", "", ANY, false),
    ("Upholds", "", ANY, false),
    ("PropagatesReloadTo", "", ANY, false),
    ("ReloadPropagatedFrom", "", ANY, false),
    ("PropagatesStopTo", "", ANY, false),
    ("StopPropagatedFrom", "", ANY, false),
    ("JoinsNamespaceOf", "", ANY, false),
    ("RequiresMountsFor", "", FOLDER, true),
    ("WantsMountsFor", "", FOLDER, true),
];

const INSTALL: &[Entry] = &[
    ("WantedBy", "unit.wanted_by", ANY, false),
    ("RequiredBy", "unit.required_by", ANY, false),
    ("Also", "unit.also", ANY, false),
    ("Alias", "unit.alias", Input::Text, false),
    ("UpheldBy", "", ANY, false),
    ("DefaultInstance", "", Input::Text, false),
];

const SERVICE: &[Entry] = &[
    (
        "Type",
        "unit.type",
        Input::Choice(&[
            ("simple", "unit.type_simple"),
            ("exec", "unit.type_exec"),
            ("oneshot", "unit.type_oneshot"),
            ("forking", "unit.type_forking"),
            ("notify", "unit.type_notify"),
            ("notify-reload", "unit.type_notify_reload"),
            ("dbus", "unit.type_dbus"),
            ("idle", "unit.type_idle"),
        ]),
        false,
    ),
    ("ExecStart", "unit.exec_start", FILE, true),
    ("ExecStartPre", "unit.exec_start_pre", FILE, true),
    ("ExecStartPost", "unit.exec_start_post", FILE, true),
    ("ExecReload", "unit.exec_reload", FILE, true),
    ("ExecStop", "unit.exec_stop", FILE, true),
    ("ExecStopPost", "", FILE, true),
    ("ExecCondition", "", FILE, true),
    (
        "Restart",
        "unit.restart",
        Input::Choice(&[
            ("no", "unit.restart_no"),
            ("on-failure", "unit.restart_on_failure"),
            ("always", "unit.restart_always"),
            ("on-success", "unit.restart_on_success"),
            ("on-abnormal", "unit.restart_on_abnormal"),
            ("on-abort", "unit.restart_on_abort"),
            ("on-watchdog", "unit.restart_on_watchdog"),
        ]),
        false,
    ),
    ("RestartSec", "unit.restart_sec", SPAN, false),
    ("RemainAfterExit", "unit.remain_after_exit", OFF, false),
    ("TimeoutStartSec", "unit.timeout_start", SPAN, false),
    ("TimeoutStopSec", "unit.timeout_stop", SPAN, false),
    ("RuntimeMaxSec", "", SPAN, false),
    ("WatchdogSec", "", SPAN, false),
    ("RestartSteps", "", Input::Number, false),
    ("RestartMaxDelaySec", "", SPAN, false),
    ("SuccessExitStatus", "", Input::Text, false),
    ("RestartPreventExitStatus", "", Input::Text, false),
    ("RestartForceExitStatus", "", Input::Text, false),
    ("PIDFile", "", FILE, false),
    ("GuessMainPID", "", ON, false),
    ("BusName", "", Input::Text, false),
    (
        "NotifyAccess",
        "",
        Input::Choice(&[("none", ""), ("main", ""), ("exec", ""), ("all", "")]),
        false,
    ),
    ("RootDirectoryStartOnly", "", OFF, false),
    ("NonBlocking", "", OFF, false),
    ("Sockets", "", Input::Units(&[UnitKind::Socket]), false),
    (
        "OOMPolicy",
        "",
        Input::Choice(&[("stop", ""), ("continue", ""), ("kill", "")]),
        false,
    ),
];

const TIMER: &[Entry] = &[
    ("OnCalendar", "unit.on_calendar", Input::Calendar, true),
    ("OnBootSec", "unit.on_boot", SPAN, false),
    ("OnStartupSec", "unit.on_startup", SPAN, false),
    ("OnActiveSec", "unit.on_active", SPAN, false),
    ("OnUnitActiveSec", "unit.on_unit_active", SPAN, false),
    ("OnUnitInactiveSec", "unit.on_unit_inactive", SPAN, false),
    ("Unit", "unit.triggers", Input::Unit(&[]), false),
    ("Persistent", "unit.persistent", OFF, false),
    ("RandomizedDelaySec", "unit.randomized_delay", SPAN, false),
    ("AccuracySec", "unit.accuracy", SPAN, false),
    ("WakeSystem", "unit.wake_system", OFF, false),
    ("FixedRandomDelay", "", OFF, false),
    ("OnClockChange", "", OFF, false),
    ("OnTimezoneChange", "", OFF, false),
    ("RemainAfterElapse", "", ON, false),
];

const SOCKET: &[Entry] = &[
    ("ListenStream", "unit.listen_stream", Input::Text, true),
    ("ListenDatagram", "unit.listen_datagram", Input::Text, true),
    ("ListenFIFO", "unit.listen_fifo", FILE, true),
    ("Accept", "unit.accept", OFF, false),
    (
        "Service",
        "unit.triggers",
        Input::Unit(&[UnitKind::Service]),
        false,
    ),
    ("SocketUser", "unit.socket_user", Input::User, false),
    ("SocketGroup", "unit.socket_group", Input::Group, false),
    ("SocketMode", "unit.socket_mode", MODE, false),
    (
        "BindIPv6Only",
        "unit.bind_ipv6",
        Input::Choice(&[("default", ""), ("both", ""), ("ipv6-only", "")]),
        false,
    ),
    ("ListenSequentialPacket", "", Input::Text, true),
    ("ListenSpecial", "", FILE, true),
    ("ListenNetlink", "", Input::Text, true),
    ("ListenMessageQueue", "", Input::Text, true),
    ("MaxConnections", "", Input::Number, false),
    ("MaxConnectionsPerSource", "", Input::Number, false),
    ("Backlog", "", Input::Number, false),
    ("BindToDevice", "", Input::Text, false),
    ("DirectoryMode", "", MODE, false),
    ("KeepAlive", "", OFF, false),
    ("NoDelay", "", OFF, false),
    ("FreeBind", "", OFF, false),
    ("ReusePort", "", OFF, false),
    ("PassCredentials", "", OFF, false),
    ("RemoveOnStop", "", OFF, false),
    ("FileDescriptorName", "", Input::Text, false),
    ("TriggerLimitIntervalSec", "", SPAN, false),
    ("TriggerLimitBurst", "", Input::Number, false),
];

const PATH: &[Entry] = &[
    ("PathChanged", "unit.path_changed", FILE, true),
    ("PathModified", "unit.path_modified", FILE, true),
    ("PathExists", "unit.path_exists", FILE, true),
    ("PathExistsGlob", "unit.path_glob", Input::Text, true),
    ("DirectoryNotEmpty", "unit.folder_not_empty", FOLDER, true),
    ("Unit", "unit.triggers", Input::Unit(&[]), false),
    ("MakeDirectory", "unit.make_folder", OFF, false),
    ("DirectoryMode", "unit.folder_mode", MODE, false),
    ("TriggerLimitIntervalSec", "", SPAN, false),
    ("TriggerLimitBurst", "", Input::Number, false),
];

const MOUNT: &[Entry] = &[
    ("What", "unit.what", FILE, false),
    ("Where", "unit.where", FOLDER, false),
    (
        "Type",
        "unit.file_system",
        Input::Suggest(&[
            "ext4", "btrfs", "xfs", "vfat", "exfat", "ntfs3", "iso9660", "nfs", "cifs", "tmpfs", "overlay",
            "none",
        ]),
        false,
    ),
    ("Options", "unit.options", Input::Text, false),
    ("DirectoryMode", "unit.folder_mode", MODE, false),
    ("TimeoutSec", "unit.timeout", SPAN, false),
    ("LazyUnmount", "", OFF, false),
    ("ForceUnmount", "", OFF, false),
    ("SloppyOptions", "", OFF, false),
    ("ReadWriteOnly", "", OFF, false),
];

const AUTOMOUNT: &[Entry] = &[
    ("Where", "unit.where", FOLDER, false),
    ("TimeoutIdleSec", "unit.timeout_idle", SPAN, false),
    ("DirectoryMode", "unit.folder_mode", MODE, false),
    ("ExtraOptions", "", Input::Text, false),
];

const SWAP: &[Entry] = &[
    ("What", "unit.what", FILE, false),
    ("Priority", "unit.priority", Input::Number, false),
    ("Options", "unit.options", Input::Text, false),
    ("TimeoutSec", "unit.timeout", SPAN, false),
];

/// Con qué entorno corren los programas de una unidad. Las tres primeras, comunes en un servicio.
const EXEC: &[Entry] = &[
    ("User", "unit.user", Input::User, false),
    ("Group", "unit.group", Input::Group, false),
    ("WorkingDirectory", "unit.working_directory", FOLDER, false),
    ("Environment", "unit.environment", Input::Text, true),
    ("EnvironmentFile", "unit.environment_file", FILE, true),
    ("StandardOutput", "unit.output", OUTPUT, false),
    ("StandardError", "unit.errors", OUTPUT, false),
    (
        "StandardInput",
        "",
        Input::Suggest(&["null", "tty", "tty-force", "tty-fail", "data", "socket"]),
        false,
    ),
    ("SyslogIdentifier", "", Input::Text, false),
    ("SupplementaryGroups", "", Input::Group, true),
    ("DynamicUser", "", OFF, false),
    (
        "UMask",
        "",
        Input::Suggest(&["0022", "0027", "0077", "0002"]),
        false,
    ),
    (
        "Nice",
        "",
        Input::Suggest(&["-10", "-5", "0", "5", "10", "19"]),
        false,
    ),
    (
        "OOMScoreAdjust",
        "",
        Input::Suggest(&["-1000", "-500", "0", "500", "1000"]),
        false,
    ),
    (
        "CPUSchedulingPolicy",
        "",
        Input::Choice(&[
            ("other", ""),
            ("batch", ""),
            ("idle", ""),
            ("fifo", ""),
            ("rr", ""),
        ]),
        false,
    ),
    (
        "IOSchedulingClass",
        "",
        Input::Choice(&[("best-effort", ""), ("realtime", ""), ("idle", "")]),
        false,
    ),
    ("TTYPath", "", FILE, false),
    ("PAMName", "", Input::Text, false),
    ("PassEnvironment", "", Input::Text, false),
    ("UnsetEnvironment", "", Input::Text, false),
    ("RootDirectory", "", FOLDER, false),
    ("RuntimeDirectory", "", Input::Text, false),
    ("StateDirectory", "", Input::Text, false),
    ("CacheDirectory", "", Input::Text, false),
    ("LogsDirectory", "", Input::Text, false),
    ("ConfigurationDirectory", "", Input::Text, false),
    ("LimitNOFILE", "", Input::Number, false),
    ("LimitNPROC", "", Input::Number, false),
    ("LimitCORE", "", Input::Suggest(&["0", "infinity"]), false),
    ("NoNewPrivileges", "", OFF, false),
    (
        "ProtectSystem",
        "",
        Input::Choice(&[("no", ""), ("yes", ""), ("full", ""), ("strict", "")]),
        false,
    ),
    (
        "ProtectHome",
        "",
        Input::Choice(&[("no", ""), ("yes", ""), ("read-only", ""), ("tmpfs", "")]),
        false,
    ),
    ("PrivateTmp", "", OFF, false),
    ("PrivateDevices", "", OFF, false),
    ("PrivateNetwork", "", OFF, false),
    ("PrivateUsers", "", OFF, false),
    ("ProtectKernelTunables", "", OFF, false),
    ("ProtectKernelModules", "", OFF, false),
    ("ProtectKernelLogs", "", OFF, false),
    ("ProtectControlGroups", "", OFF, false),
    ("ProtectClock", "", OFF, false),
    ("ProtectHostname", "", OFF, false),
    (
        "ProtectProc",
        "",
        Input::Choice(&[
            ("default", ""),
            ("noaccess", ""),
            ("invisible", ""),
            ("ptraceable", ""),
        ]),
        false,
    ),
    ("RestrictRealtime", "", OFF, false),
    ("RestrictSUIDSGID", "", OFF, false),
    ("RestrictNamespaces", "", OFF, false),
    ("RestrictAddressFamilies", "", Input::Text, false),
    ("LockPersonality", "", OFF, false),
    ("MemoryDenyWriteExecute", "", OFF, false),
    (
        "SystemCallFilter",
        "",
        Input::Suggest(&["@system-service", "@basic-io", "~@privileged", "~@resources"]),
        true,
    ),
    ("SystemCallArchitectures", "", Input::Suggest(&["native"]), false),
    ("CapabilityBoundingSet", "", Input::Text, true),
    ("AmbientCapabilities", "", Input::Text, true),
    ("ReadWritePaths", "", FOLDER, true),
    ("ReadOnlyPaths", "", FOLDER, true),
    ("InaccessiblePaths", "", FOLDER, true),
    (
        "KillMode",
        "",
        Input::Choice(&[
            ("control-group", ""),
            ("mixed", ""),
            ("process", ""),
            ("none", ""),
        ]),
        false,
    ),
    (
        "KillSignal",
        "",
        Input::Choice(&[
            ("SIGTERM", ""),
            ("SIGINT", ""),
            ("SIGQUIT", ""),
            ("SIGHUP", ""),
            ("SIGKILL", ""),
            ("SIGUSR1", ""),
            ("SIGUSR2", ""),
        ]),
        false,
    ),
    ("SendSIGKILL", "", ON, false),
    ("SendSIGHUP", "", OFF, false),
];

const OUTPUT: Input = Input::Suggest(&[
    "journal",
    "null",
    "inherit",
    "tty",
    "journal+console",
    "kmsg",
    "socket",
]);

const RESOURCES: &[Entry] = &[
    ("MemoryMax", "unit.memory_max", BYTES, false),
    ("CPUQuota", "unit.cpu_quota", Input::Amount(PERCENT), false),
    ("TasksMax", "unit.tasks_max", Input::Number, false),
    ("MemoryHigh", "", BYTES, false),
    ("MemorySwapMax", "", BYTES, false),
    ("MemoryLow", "", BYTES, false),
    ("CPUWeight", "", Input::Number, false),
    ("IOWeight", "", Input::Number, false),
    ("AllowedCPUs", "", Input::Text, false),
    ("Slice", "", Input::Unit(&[UnitKind::Slice]), false),
    ("Delegate", "", OFF, false),
    ("IPAddressAllow", "", Input::Text, true),
    ("IPAddressDeny", "", Input::Text, true),
    (
        "DevicePolicy",
        "",
        Input::Choice(&[("auto", ""), ("closed", ""), ("strict", "")]),
        false,
    ),
];

/// Las opciones de un tipo de unidad, en el orden en que se ven.
pub fn items(kind: UnitKind, scope: Scope) -> Vec<Item> {
    let mut items = Vec::new();
    let mut add = |page, section, entries: &[Entry], common: bool| {
        for &(key, label, input, many) in entries {
            // Las unidades de un usuario corren siempre con él.
            if scope == Scope::User && matches!(key, "User" | "Group" | "SocketUser" | "SocketGroup") {
                continue;
            }
            items.push(Item {
                page,
                section,
                key,
                label: if common { label } else { "" },
                input,
                many,
            });
        }
    };
    add(Page::General, "Unit", GENERAL, true);
    if let Some(section) = kind.section() {
        let own: &[Entry] = match kind {
            UnitKind::Service => SERVICE,
            UnitKind::Timer => TIMER,
            UnitKind::Socket => SOCKET,
            UnitKind::Path => PATH,
            UnitKind::Mount => MOUNT,
            UnitKind::Automount => AUTOMOUNT,
            UnitKind::Swap => SWAP,
            _ => &[],
        };
        add(Page::Own, section, own, true);
        let runs = matches!(
            kind,
            UnitKind::Service | UnitKind::Socket | UnitKind::Mount | UnitKind::Swap
        );
        if runs {
            add(Page::Own, section, EXEC, kind == UnitKind::Service);
        }
        if runs || kind == UnitKind::Slice {
            let common = matches!(kind, UnitKind::Service | UnitKind::Slice);
            add(Page::Own, section, RESOURCES, common);
        }
    }
    add(Page::Dependencies, "Unit", DEPENDENCIES, true);
    add(Page::Install, "Install", INSTALL, true);
    items
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn an_option_is_there_once() {
        for scope in Scope::ALL {
            for kind in UnitKind::ALL {
                let mut seen = HashSet::new();
                for item in items(kind, scope) {
                    assert!(seen.insert((item.section, item.key)), "{kind:?}: {}", item.key);
                }
                for needed in kind.required().iter().flat_map(|group| group.iter()) {
                    let known = seen.iter().any(|(_, key)| key == needed);
                    assert!(known || *needed == "ListenUSBFunction", "{kind:?}: {needed}");
                }
            }
        }
    }

    #[test]
    fn the_kind_is_in_the_name() {
        assert_eq!(UnitKind::of("getty@tty1.service"), Some(UnitKind::Service));
        assert_eq!(UnitKind::of("-.mount"), Some(UnitKind::Mount));
        assert_eq!(UnitKind::of("nada"), None);
    }
}
