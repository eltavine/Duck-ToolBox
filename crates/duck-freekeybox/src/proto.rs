//! Generated protobuf messages and enums from `Keybox-Distribution-Backend/proto`.

#![allow(clippy::all, dead_code, rustdoc::all)]

pub mod google {
    pub mod rpc {
        include!(concat!(env!("OUT_DIR"), "/google.rpc.rs"));
    }
}

pub mod freekeybox {
    pub mod kernel {
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/freekeybox.kernel.v1.rs"));
        }
    }

    pub mod client_auth {
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/freekeybox.client_auth.v1.rs"));
        }
    }

    pub mod entitlements {
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/freekeybox.entitlements.v1.rs"));
        }
    }

    pub mod inventory {
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/freekeybox.inventory.v1.rs"));
        }
    }

    pub mod afdian {
        pub mod v1 {
            include!(concat!(env!("OUT_DIR"), "/freekeybox.afdian.v1.rs"));
        }
    }
}
