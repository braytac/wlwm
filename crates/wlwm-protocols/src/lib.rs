//! Protocolos Wayland propios, generados desde `protocols/`.

/// `wlwm-preview-v1`: ventanas en vivo sobre un panel.
pub mod preview {
    #[cfg(feature = "client")]
    pub mod client {
        #![allow(non_upper_case_globals, unused, clippy::all)]

        use wayland_client;
        use wayland_client::protocol::*;
        use wayland_protocols_wlr::foreign_toplevel::v1::client::*;

        pub mod __interfaces {
            use wayland_client::protocol::__interfaces::*;
            use wayland_protocols_wlr::foreign_toplevel::v1::client::__interfaces::*;
            wayland_scanner::generate_interfaces!("../../protocols/wlwm-preview-v1.xml");
        }
        use self::__interfaces::*;

        wayland_scanner::generate_client_code!("../../protocols/wlwm-preview-v1.xml");
    }

    #[cfg(feature = "server")]
    pub mod server {
        #![allow(non_upper_case_globals, unused, clippy::all)]

        use wayland_protocols_wlr::foreign_toplevel::v1::server::*;
        use wayland_server;
        use wayland_server::protocol::*;

        pub mod __interfaces {
            use wayland_protocols_wlr::foreign_toplevel::v1::server::__interfaces::*;
            use wayland_server::protocol::__interfaces::*;
            wayland_scanner::generate_interfaces!("../../protocols/wlwm-preview-v1.xml");
        }
        use self::__interfaces::*;

        wayland_scanner::generate_server_code!("../../protocols/wlwm-preview-v1.xml");
    }
}
