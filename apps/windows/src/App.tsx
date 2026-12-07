import { DashboardView } from "./components/DashboardView";
import { FloatingWidgetView } from "./components/FloatingWidgetView";
import { useUsagePulseState } from "./hooks/useUsagePulseState";

export function App() {
  const pulse = useUsagePulseState();
  const params = new URLSearchParams(window.location.search);
  const isWidget = params.get("window") === "widget";

  if (isWidget) {
    return <FloatingWidgetView pulse={pulse} />;
  }
  return <DashboardView pulse={pulse} />;
}
