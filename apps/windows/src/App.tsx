import pricingCatalog from "../../../shared/pricing.json";

export function App() {
  const params = new URLSearchParams(window.location.search);
  const viewMode = params.get("window") === "widget" ? "widget" : "dashboard";

  return (
    <main className="min-h-screen bg-slate-950/95 p-6 text-slate-100">
      <div className="mx-auto max-w-3xl rounded-2xl border border-slate-800 bg-slate-900/90 p-5 shadow-xl">
        <div className="flex items-center justify-between">
          <div>
            <h1 className="text-lg font-semibold tracking-tight text-white">
              UsagePulse
            </h1>
            <p className="text-xs text-slate-400">
              Mode: {viewMode} · Pricing Catalog v{pricingCatalog.schemaVersion} (
              {pricingCatalog.models.length} models loaded)
            </p>
          </div>
          <span className="rounded-full bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-emerald-400">
            안정
          </span>
        </div>
      </div>
    </main>
  );
}
