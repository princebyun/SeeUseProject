import { DashboardView } from "./components/DashboardView";
import { useUsagePulseState } from "./hooks/useUsagePulseState";

export function App() {
  const pulse = useUsagePulseState();
  return <DashboardView pulse={pulse} />;
}
