use bridge_ipc::{LicenseStatusDto, Request};
use clap::Subcommand;
use serde_json::json;

#[derive(Subcommand)]
pub(crate) enum LicenseAction {
    /// Show the current license or trial status and entitlements.
    Status,
    /// Activate a signed offline `BRIDGE-PRO-...` license key.
    Activate { key: String },
    /// Remove the currently installed license key (reverts to trial or Free tier).
    Clear,
}

pub(crate) fn to_request(action: LicenseAction) -> Request {
    match action {
        LicenseAction::Status => Request::GetLicense,
        LicenseAction::Activate { key } => Request::ActivateLicense { key },
        LicenseAction::Clear => Request::ClearLicense,
    }
}

pub(crate) fn print_license(status: &LicenseStatusDto, as_json: bool) {
    if as_json {
        println!(
            "{}",
            json!({
                "tier": status.tier,
                "active": status.active,
                "holder": status.holder,
                "license_id": status.license_id,
                "expires_at": status.expires_at,
                "trial_days_left": status.trial_days_left,
                "max_devices": status.max_devices,
                "fleet_control_enabled": status.fleet_control_enabled,
                "advanced_midi_enabled": status.advanced_midi_enabled,
                "expired": status.expired,
            })
        );
        return;
    }

    println!(
        "tier:            {} ({})",
        status.tier,
        if status.active { "active" } else { "free" }
    );
    if status.tier == "trial" {
        println!("trial days left: {}", status.trial_days_left);
    }
    if let Some(holder) = &status.holder {
        println!("holder:          {holder}");
    }
    if let Some(id) = &status.license_id {
        println!("license id:      {id}");
    }
    if let Some(exp) = status.expires_at {
        println!("expires at:      {exp} (unix)");
    } else if status.tier == "pro" || status.tier == "team" {
        println!("expires at:      never (lifetime)");
    }
    if status.expired {
        println!("notice:          installed license expired — running on Free tier");
    }
    if status.max_devices == 0 {
        println!("max devices:     unlimited");
    } else {
        println!("max devices:     {}", status.max_devices);
    }
    println!(
        "fleet control:   {}",
        if status.fleet_control_enabled {
            "enabled"
        } else {
            "pro required"
        }
    );
    println!(
        "advanced midi:   {}",
        if status.advanced_midi_enabled {
            "enabled"
        } else {
            "pro required"
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Command};
    use clap::Parser;

    #[test]
    fn parses_license_subcommands_and_maps_to_ipc_requests() {
        let st = Cli::try_parse_from(["bridge", "--json", "license", "status"]).unwrap();
        assert!(st.json);
        let Command::License { action } = st.command else {
            panic!("expected License command");
        };
        assert_eq!(to_request(action), Request::GetLicense);

        let act =
            Cli::try_parse_from(["bridge", "license", "activate", "BRIDGE-PRO-abc.def"]).unwrap();
        let Command::License { action } = act.command else {
            panic!("expected License command");
        };
        assert_eq!(
            to_request(action),
            Request::ActivateLicense {
                key: "BRIDGE-PRO-abc.def".into()
            }
        );

        let clr = Cli::try_parse_from(["bridge", "license", "clear"]).unwrap();
        let Command::License { action } = clr.command else {
            panic!("expected License command");
        };
        assert_eq!(to_request(action), Request::ClearLicense);
    }
}
