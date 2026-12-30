//! Offline Rust → TypeScript IPC type & command binding generator (X1 / D4).
//!
//! Uses `schemars` (already locked in `Cargo.lock`) to reflect exact Rust `serde` wire schemas
//! into `apps/windows/src/types/ipc.generated.ts`, and verifies in `cargo test --offline` that
//! the generated TS file never drifts from Rust definitions and never leaks `AccountCredentials`.

use crate::auth::DetectedCliCredentials;
use crate::events::{
    EVT_ACCOUNTS_UPDATED, EVT_POLL_STATUS_UPDATED, EVT_QUOTAS_UPDATED, EVT_SETTINGS_UPDATED,
};
use crate::models::{
    AccountPollStatus, AccountQuotaSnapshot, AppSettings, AppSettingsPatch, AuthMethod, AuthStatus,
    CompactResetMode, ModelPricingOverride, PersistedState, PollState, ProviderAccount,
    ProviderType, QuotaDisplayMode, QuotaWindow, RefreshReport, RefreshSkipReason, SkippedRefresh,
    TokenBucket, WidgetPosition, WindowKind,
    DEFAULT_POLLING_INTERVAL_SECONDS, DEFAULT_WIDGET_COMPACT_HEIGHT,
    DEFAULT_WIDGET_EXPANDED_HEIGHT, DEFAULT_WIDGET_OPACITY, DEFAULT_WIDGET_WIDTH,
    MAX_WIDGET_OPACITY, MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS, MIN_POLLING_INTERVAL_SECONDS,
    MIN_WIDGET_OPACITY, WIDGET_COMPACT_MAX_HEIGHT, WIDGET_COMPACT_MIN_HEIGHT,
    WIDGET_EXPANDED_MAX_HEIGHT, WIDGET_EXPANDED_MIN_HEIGHT, WIDGET_MAX_WIDTH, WIDGET_MIN_WIDTH,
};
use crate::providers::antigravity::AntigravityDetection;
use crate::providers::claude::ClaudeOrganizationOption;
use crate::providers::scheduler::{
    CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS, MANUAL_REFRESH_COOLDOWN_SECS,
};
use crate::tokens::pricing::{
    CurrencyDefaults, DailyTokenBar, FallbackPricingMap, LocalTokenAnalytics, ModelPricingEntry,
    ModelTokenCostSummary, PeriodCostSummary, PricingCatalog, RateCard, SubscriptionPreset,
};
use crate::{AddClaudeSessionInput, UpdateAccountMetadataInput};
use schemars::gen::SchemaSettings;
use schemars::schema::{InstanceType, Schema, SchemaObject, SingleOrVec};
use schemars::JsonSchema;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Non-nullable fields that are `#[serde(default)]` in Rust and intentionally optional in TS
/// object literals (e.g., `shared/pricing.json` entries and UI fixtures).
const OPTIONAL_DEFAULT_FIELDS: &[(&str, &str)] = &[
    ("ProviderAccount", "planCustomized"),
    ("SubscriptionPreset", "isPlaceholder"),
    ("TokenBucket", "cacheWrite1hTokens"),
];

fn ref_name(reference: &str) -> &str {
    reference
        .strip_prefix("#/definitions/")
        .unwrap_or(reference)
}

fn is_null_schema(schema: &Schema) -> bool {
    match schema {
        Schema::Object(obj) => matches!(
            obj.instance_type.as_ref(),
            Some(SingleOrVec::Single(t)) if **t == InstanceType::Null
        ),
        Schema::Bool(_) => false,
    }
}

fn schema_to_ts(schema: &Schema) -> (String, bool) {
    let Schema::Object(obj) = schema else {
        return ("unknown".to_string(), false);
    };

    if let Some(ref reference) = obj.reference {
        return (ref_name(reference).to_string(), false);
    }

    if let Some(ref enum_vals) = obj.enum_values {
        let mut nullable = false;
        let mut variants = Vec::new();
        for v in enum_vals {
            if v.is_null() {
                nullable = true;
            } else if let Some(s) = v.as_str() {
                variants.push(format!("\"{s}\""));
            } else {
                variants.push(v.to_string());
            }
        }
        return (variants.join(" | "), nullable);
    }

    if let Some(ref sub) = obj.subschemas {
        if let Some(variants) = sub.any_of.as_ref().or(sub.one_of.as_ref()) {
            let mut nullable = false;
            let mut parts = Vec::new();
            for v in variants {
                if is_null_schema(v) {
                    nullable = true;
                } else {
                    let (ts, inner_null) = schema_to_ts(v);
                    nullable |= inner_null;
                    if !parts.contains(&ts) {
                        parts.push(ts);
                    }
                }
            }
            return (parts.join(" | "), nullable);
        }
        if let Some(ref all_of) = sub.all_of {
            if all_of.len() == 1 {
                return schema_to_ts(&all_of[0]);
            }
            let parts: Vec<String> = all_of.iter().map(|s| schema_to_ts(s).0).collect();
            return (parts.join(" & "), false);
        }
    }

    if let Some(ref inst) = obj.instance_type {
        match inst {
            SingleOrVec::Single(single) => return single_instance_to_ts(**single, obj),
            SingleOrVec::Vec(types) => {
                let mut nullable = false;
                let mut parts = Vec::new();
                for t in types {
                    if *t == InstanceType::Null {
                        nullable = true;
                    } else {
                        let (ts, _) = single_instance_to_ts(*t, obj);
                        if !parts.contains(&ts) {
                            parts.push(ts);
                        }
                    }
                }
                return (parts.join(" | "), nullable);
            }
        }
    }

    ("unknown".to_string(), false)
}

fn single_instance_to_ts(inst: InstanceType, obj: &SchemaObject) -> (String, bool) {
    match inst {
        InstanceType::Null => ("null".to_string(), true),
        InstanceType::Boolean => ("boolean".to_string(), false),
        // Preserve X1 rule: u64 / u32 / f64 emit as JS `number` (never `bigint`).
        InstanceType::Integer | InstanceType::Number => ("number".to_string(), false),
        InstanceType::String => ("string".to_string(), false),
        InstanceType::Array => {
            let elem_ts = obj
                .array
                .as_ref()
                .and_then(|a| a.items.as_ref())
                .map(|items| match items {
                    SingleOrVec::Single(s) => {
                        let (inner, nullable) = schema_to_ts(s);
                        if nullable {
                            format!("({inner} | null)")
                        } else {
                            inner
                        }
                    }
                    SingleOrVec::Vec(list) => {
                        let parts: Vec<String> = list.iter().map(|s| schema_to_ts(s).0).collect();
                        format!("[{}]", parts.join(", "))
                    }
                })
                .unwrap_or_else(|| "unknown".to_string());
            let formatted = if elem_ts.contains(" | ") {
                format!("({elem_ts})[]")
            } else {
                format!("{elem_ts}[]")
            };
            (formatted, false)
        }
        InstanceType::Object => {
            if let Some(ref object_val) = obj.object {
                if let Some(ref addl) = object_val.additional_properties {
                    let (val_ts, nullable) = schema_to_ts(addl);
                    let full_val = if nullable {
                        format!("{val_ts} | null")
                    } else {
                        val_ts
                    };
                    return (format!("Record<string, {full_val}>"), false);
                }
            }
            ("Record<string, unknown>".to_string(), false)
        }
    }
}

fn collect_object_properties(
    obj: &SchemaObject,
    defs: &BTreeMap<String, SchemaObject>,
    out: &mut Vec<(String, Schema)>,
) {
    if let Some(ref object_val) = obj.object {
        for (prop_name, prop_schema) in &object_val.properties {
            if !out.iter().any(|(n, _)| n == prop_name) {
                out.push((prop_name.clone(), prop_schema.clone()));
            }
        }
    }
    if let Some(ref sub) = obj.subschemas {
        if let Some(ref all_of) = sub.all_of {
            for item in all_of {
                if let Schema::Object(sub_obj) = item {
                    if let Some(ref reference) = sub_obj.reference {
                        if let Some(target) = defs.get(ref_name(reference)) {
                            collect_object_properties(target, defs, out);
                        }
                    } else {
                        collect_object_properties(sub_obj, defs, out);
                    }
                }
            }
        }
    }
}

fn register_type<T: JsonSchema>(
    gen: &mut schemars::gen::SchemaGenerator,
    roots: &mut BTreeMap<String, SchemaObject>,
) {
    let root = gen.root_schema_for::<T>();
    let name = T::schema_name();
    roots.insert(name, root.schema);
    for (def_name, def_schema) in root.definitions {
        if let Schema::Object(obj) = def_schema {
            roots.entry(def_name).or_insert(obj);
        }
    }
}

pub fn generate_ipc_typescript() -> String {
    let settings = SchemaSettings::draft07().with(|s| {
        s.inline_subschemas = false;
    });
    let mut gen = settings.into_generator();
    let mut defs: BTreeMap<String, SchemaObject> = BTreeMap::new();

    // Register every IPC type (NEVER Vault/AccountCredentials!).
    register_type::<ProviderType>(&mut gen, &mut defs);
    register_type::<AuthMethod>(&mut gen, &mut defs);
    register_type::<AuthStatus>(&mut gen, &mut defs);
    register_type::<WindowKind>(&mut gen, &mut defs);
    register_type::<QuotaDisplayMode>(&mut gen, &mut defs);
    register_type::<CompactResetMode>(&mut gen, &mut defs);
    register_type::<ProviderAccount>(&mut gen, &mut defs);
    register_type::<QuotaWindow>(&mut gen, &mut defs);
    register_type::<AccountQuotaSnapshot>(&mut gen, &mut defs);
    register_type::<TokenBucket>(&mut gen, &mut defs);
    register_type::<ModelPricingOverride>(&mut gen, &mut defs);
    register_type::<WidgetPosition>(&mut gen, &mut defs);
    register_type::<AppSettings>(&mut gen, &mut defs);
    register_type::<AppSettingsPatch>(&mut gen, &mut defs);
    register_type::<PersistedState>(&mut gen, &mut defs);
    register_type::<PollState>(&mut gen, &mut defs);
    register_type::<AccountPollStatus>(&mut gen, &mut defs);
    register_type::<RefreshSkipReason>(&mut gen, &mut defs);
    register_type::<SkippedRefresh>(&mut gen, &mut defs);
    register_type::<RefreshReport>(&mut gen, &mut defs);
    register_type::<DetectedCliCredentials>(&mut gen, &mut defs);
    register_type::<AntigravityDetection>(&mut gen, &mut defs);
    register_type::<CurrencyDefaults>(&mut gen, &mut defs);
    register_type::<SubscriptionPreset>(&mut gen, &mut defs);
    register_type::<RateCard>(&mut gen, &mut defs);
    register_type::<ModelPricingEntry>(&mut gen, &mut defs);
    register_type::<FallbackPricingMap>(&mut gen, &mut defs);
    register_type::<PricingCatalog>(&mut gen, &mut defs);
    register_type::<PeriodCostSummary>(&mut gen, &mut defs);
    register_type::<DailyTokenBar>(&mut gen, &mut defs);
    register_type::<ModelTokenCostSummary>(&mut gen, &mut defs);
    register_type::<LocalTokenAnalytics>(&mut gen, &mut defs);
    register_type::<AddClaudeSessionInput>(&mut gen, &mut defs);
    register_type::<UpdateAccountMetadataInput>(&mut gen, &mut defs);
    register_type::<ClaudeOrganizationOption>(&mut gen, &mut defs);

    let ordered_names = [
        "ProviderType",
        "AuthMethod",
        "AuthStatus",
        "WindowKind",
        "QuotaDisplayMode",
        "CompactResetMode",
        "ProviderAccount",
        "QuotaWindow",
        "AccountQuotaSnapshot",
        "TokenBucket",
        "ModelPricingOverride",
        "WidgetPosition",
        "AppSettings",
        "AppSettingsPatch",
        "PersistedState",
        "PollState",
        "AccountPollStatus",
        "RefreshSkipReason",
        "SkippedRefresh",
        "RefreshReport",
        "DetectedCliCredentials",
        "AntigravityDetection",
        "CurrencyDefaults",
        "SubscriptionPreset",
        "RateCard",
        "ModelPricingEntry",
        "FallbackPricingMap",
        "PricingCatalog",
        "PeriodCostSummary",
        "DailyTokenBar",
        "ModelTokenCostSummary",
        "LocalTokenAnalytics",
        "AddClaudeSessionInput",
        "UpdateAccountMetadataInput",
        "ClaudeOrganizationOption",
    ];

    let mut out = String::new();
    out.push_str(
        "// AUTO-GENERATED from Rust IPC types via schemars (`cargo test --offline ipc_typescript_bindings_are_up_to_date`).\n",
    );
    out.push_str("// To regenerate after editing Rust IPC models, run:\n");
    out.push_str(
        "//   $env:UPDATE_IPC_TYPES='1'; cargo test --offline --manifest-path apps/windows/src-tauri/Cargo.toml ipc_typescript_bindings_are_up_to_date\n\n",
    );

    for name in ordered_names {
        let obj = defs
            .get(name)
            .unwrap_or_else(|| panic!("missing schema definition for {name}"));

        if obj.enum_values.is_some() {
            let (union_ts, _) = schema_to_ts(&Schema::Object(obj.clone()));
            out.push_str(&format!("export type {name} = {union_ts};\n\n"));
            continue;
        }

        let mut props = Vec::new();
        collect_object_properties(obj, &defs, &mut props);
        out.push_str(&format!("export interface {name} {{\n"));
        for (prop_name, prop_schema) in props {
            let (ts_type, nullable) = schema_to_ts(&prop_schema);
            let is_opt_default = OPTIONAL_DEFAULT_FIELDS
                .iter()
                .any(|&(t, f)| t == name && f == prop_name);
            if nullable {
                out.push_str(&format!("  {prop_name}?: {ts_type} | null;\n"));
            } else if is_opt_default {
                out.push_str(&format!("  {prop_name}?: {ts_type};\n"));
            } else {
                out.push_str(&format!("  {prop_name}: {ts_type};\n"));
            }
        }
        out.push_str("}\n\n");
    }

    // Event names generated straight from Rust `events.rs` constants (X4).
    out.push_str("export const TAURI_EVENTS = {\n");
    out.push_str(&format!("  QUOTAS_UPDATED: \"{EVT_QUOTAS_UPDATED}\",\n"));
    out.push_str(&format!("  ACCOUNTS_UPDATED: \"{EVT_ACCOUNTS_UPDATED}\",\n"));
    out.push_str(&format!("  SETTINGS_UPDATED: \"{EVT_SETTINGS_UPDATED}\",\n"));
    out.push_str(&format!("  POLL_STATUS_UPDATED: \"{EVT_POLL_STATUS_UPDATED}\",\n"));
    out.push_str("} as const;\n\n");
    out.push_str("export type TauriEventName = (typeof TAURI_EVENTS)[keyof typeof TAURI_EVENTS];\n\n");

    // Shared timing & widget bounds generated straight from Rust constants (WK-3 / X2).
    out.push_str("export const IPC_LIMITS = {\n");
    out.push_str(&format!(
        "  MANUAL_REFRESH_COOLDOWN_SECONDS: {MANUAL_REFRESH_COOLDOWN_SECS},\n"
    ));
    out.push_str(&format!(
        "  CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECONDS: {CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS},\n"
    ));
    out.push_str(&format!(
        "  DEFAULT_POLLING_INTERVAL_SECONDS: {DEFAULT_POLLING_INTERVAL_SECONDS},\n"
    ));
    out.push_str(&format!(
        "  MIN_POLLING_INTERVAL_SECONDS: {MIN_POLLING_INTERVAL_SECONDS},\n"
    ));
    out.push_str(&format!(
        "  MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS: {MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS},\n"
    ));
    out.push_str(&format!("  DEFAULT_WIDGET_OPACITY: {DEFAULT_WIDGET_OPACITY},\n"));
    out.push_str(&format!("  MIN_WIDGET_OPACITY: {MIN_WIDGET_OPACITY},\n"));
    out.push_str(&format!("  MAX_WIDGET_OPACITY: {MAX_WIDGET_OPACITY},\n"));
    out.push_str(&format!("  DEFAULT_WIDGET_WIDTH: {DEFAULT_WIDGET_WIDTH},\n"));
    out.push_str(&format!(
        "  DEFAULT_WIDGET_COMPACT_HEIGHT: {DEFAULT_WIDGET_COMPACT_HEIGHT},\n"
    ));
    out.push_str(&format!(
        "  DEFAULT_WIDGET_EXPANDED_HEIGHT: {DEFAULT_WIDGET_EXPANDED_HEIGHT},\n"
    ));
    out.push_str(&format!("  WIDGET_MIN_WIDTH: {WIDGET_MIN_WIDTH},\n"));
    out.push_str(&format!("  WIDGET_MAX_WIDTH: {WIDGET_MAX_WIDTH},\n"));
    out.push_str(&format!(
        "  WIDGET_COMPACT_MIN_HEIGHT: {WIDGET_COMPACT_MIN_HEIGHT},\n"
    ));
    out.push_str(&format!(
        "  WIDGET_COMPACT_MAX_HEIGHT: {WIDGET_COMPACT_MAX_HEIGHT},\n"
    ));
    out.push_str(&format!(
        "  WIDGET_EXPANDED_MIN_HEIGHT: {WIDGET_EXPANDED_MIN_HEIGHT},\n"
    ));
    out.push_str(&format!(
        "  WIDGET_EXPANDED_MAX_HEIGHT: {WIDGET_EXPANDED_MAX_HEIGHT},\n"
    ));
    out.push_str("} as const;\n\n");

    // Typed Tauri command map matching `tauri::generate_handler![...]` in `lib.rs`.
    out.push_str("export interface TauriCommandMap {\n");
    for &(name, sig) in TAURI_COMMAND_SPECS {
        out.push_str(&format!("  {name}: {sig};\n"));
    }
    out.push_str("}\n");

    out
}

/// Single declaration list of Tauri commands mirrored into `TauriCommandMap` and verified against
/// `tauri::generate_handler![...]` in `src/lib.rs` (RS-13).
const TAURI_COMMAND_SPECS: &[(&str, &str)] = &[
    ("get_persisted_state", "{ args: undefined; result: PersistedState }"),
    ("get_poll_status", "{ args: undefined; result: AccountPollStatus[] }"),
    ("get_pricing_catalog", "{ args: undefined; result: PricingCatalog }"),
    ("get_local_token_analytics", "{ args: { monthKey: string | null }; result: LocalTokenAnalytics }"),
    ("list_accounts", "{ args: undefined; result: ProviderAccount[] }"),
    ("detect_local_cli_credentials", "{ args: undefined; result: DetectedCliCredentials }"),
    ("detect_antigravity", "{ args: undefined; result: AntigravityDetection }"),
    ("connect_antigravity_account", "{ args: { alias: string | null }; result: ProviderAccount }"),
    ("import_claude_cli_account", "{ args: { alias: string }; result: ProviderAccount }"),
    ("import_gemini_cli_account", "{ args: { alias: string }; result: ProviderAccount }"),
    ("open_claude_webview_login", "{ args: { alias: string; planPresetId?: string | null; accountId?: string | null }; result: void }"),
    ("refresh_all_quotas", "{ args: undefined; result: RefreshReport }"),
    ("refresh_account_quota", "{ args: { accountId: string }; result: RefreshReport }"),
    ("add_claude_session_account", "{ args: { input: AddClaudeSessionInput }; result: ProviderAccount }"),
    ("update_account_metadata", "{ args: { input: UpdateAccountMetadataInput }; result: ProviderAccount }"),
    ("set_account_enabled", "{ args: { accountId: string; enabled: boolean }; result: ProviderAccount }"),
    ("list_claude_organizations", "{ args: { accountId: string }; result: ClaudeOrganizationOption[] }"),
    ("select_claude_organization", "{ args: { accountId: string; organization: ClaudeOrganizationOption }; result: ProviderAccount }"),
    ("delete_account", "{ args: { accountId: string }; result: boolean }"),
    ("patch_app_settings", "{ args: { patch: AppSettingsPatch }; result: AppSettings }"),
    ("set_widget_click_through", "{ args: { enabled: boolean }; result: AppSettings }"),
    ("set_widget_expanded", "{ args: { expanded: boolean }; result: AppSettings }"),
    ("save_widget_size", "{ args: { width: number; height: number }; result: AppSettings }"),
    ("get_autostart", "{ args: undefined; result: boolean }"),
    ("set_autostart", "{ args: { enabled: boolean }; result: boolean }"),
    ("open_dashboard_window", "{ args: undefined; result: void }"),
    ("open_diagnostic_log", "{ args: undefined; result: void }"),
    ("report_ui_error", "{ args: { message: string }; result: void }"),
];

fn extract_generate_handler_commands(lib_rs: &str) -> Vec<String> {
    let start = lib_rs
        .find("tauri::generate_handler![")
        .expect("tauri::generate_handler![ not found in src/lib.rs");
    let after = &lib_rs[start + "tauri::generate_handler![".len()..];
    let end = after
        .find(']')
        .expect("closing ] for tauri::generate_handler! not found");
    after[..end]
        .split(',')
        .map(|raw| {
            // Strip any inline `// ...` comments before trimming identifier.
            raw.lines()
                .map(|l| l.split("//").next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

#[test]
fn tauri_command_map_matches_generate_handler_exactly() {
    let lib_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("lib.rs");
    let lib_src = fs::read_to_string(&lib_path).expect("failed to read src/lib.rs");
    let handler_cmds = extract_generate_handler_commands(&lib_src);
    let spec_cmds: Vec<String> = TAURI_COMMAND_SPECS
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    assert_eq!(
        spec_cmds, handler_cmds,
        "TAURI_COMMAND_SPECS in ipc_schema.rs drifted from tauri::generate_handler![...] in src/lib.rs"
    );
}

#[test]
fn ipc_typescript_bindings_are_up_to_date() {
    let generated = generate_ipc_typescript();

    // Security & compatibility invariants (X1):
    assert!(
        !generated.contains("AccountCredentials"),
        "vault secrets must never be exported to TypeScript"
    );
    assert!(
        !generated.contains("bigint"),
        "u64 fields must export as JS number, not bigint"
    );
    assert!(generated.contains("export interface ModelPricingOverride"));
    assert!(generated.contains("fallbackPricing: FallbackPricingMap;"));
    assert!(generated.contains("week7d: PeriodCostSummary;"));
    assert!(generated.contains("month30d: PeriodCostSummary;"));
    assert!(generated.contains("byModel30d: ModelTokenCostSummary[];"));
    assert!(generated.contains("inputPerMillionUsd: number;"));

    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("types")
        .join("ipc.generated.ts");

    if std::env::var_os("UPDATE_IPC_TYPES").is_some() {
        fs::write(&target, &generated).expect("failed to write ipc.generated.ts");
        return;
    }

    let on_disk = fs::read_to_string(&target)
        .expect("apps/windows/src/types/ipc.generated.ts missing; regenerate with UPDATE_IPC_TYPES=1")
        .replace("\r\n", "\n");
    assert_eq!(
        on_disk, generated,
        "ipc.generated.ts is out of date with Rust IPC structs; regenerate with UPDATE_IPC_TYPES=1"
    );
}
