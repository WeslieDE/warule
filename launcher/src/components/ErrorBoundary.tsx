import { Component, type ReactNode } from "react";
import { t } from "../lib/i18n";

export default class ErrorBoundary extends Component<{ children: ReactNode; onBack: () => void }, { err: Error | null }> {
  state = { err: null as Error | null };
  static getDerivedStateFromError(err: Error) { return { err }; }
  componentDidCatch(err: Error) { console.error(err); }
  render() {
    if (!this.state.err) return this.props.children;
    return (
      <div className="p-8">
        <h2 className="text-xl font-bold text-white">{t("error.title")}</h2>
        <p className="mt-2 text-sm text-slate-400">{this.state.err.message}</p>
        <button className="btn-primary mt-4" onClick={() => { this.setState({ err: null }); this.props.onBack(); }}>{t("error.continue")}</button>
      </div>
    );
  }
}
