// Client state: the latest backend snapshot plus ephemeral UI flags.
import { api, Snapshot, StatusInfo, SessionSpec, Cluster, Group, ViewRef } from "./api";

type Listener = () => void;

class Store {
  snap!: Snapshot;
  /** Sessions that changed to waiting/finished while not visible. */
  attention = new Set<string>();
  focused: string | null = null;
  private listeners = new Set<Listener>();
  private statusListeners = new Set<(id: string, prev: StatusInfo | undefined, info: StatusInfo) => void>();
  private refreshTimer: number | undefined;

  async init() {
    this.snap = await api.snapshot();
    await api.onWorkspaceChanged(() => this.scheduleRefresh());
    await api.onStatus((id, info) => {
      const prev = this.snap.statuses[id];
      this.snap.statuses[id] = info;
      this.statusListeners.forEach((l) => l(id, prev, info));
      this.emit();
    });
  }

  scheduleRefresh() {
    clearTimeout(this.refreshTimer);
    this.refreshTimer = window.setTimeout(() => this.refresh(), 40);
  }

  async refresh() {
    this.snap = await api.snapshot();
    this.emit();
  }

  on(l: Listener) { this.listeners.add(l); }
  onStatus(l: (id: string, prev: StatusInfo | undefined, info: StatusInfo) => void) { this.statusListeners.add(l); }
  emit() { this.listeners.forEach((l) => l()); }

  get ws() { return this.snap.workspace; }
  session(id: string): SessionSpec | undefined { return this.ws.sessions.find((s) => s.id === id); }
  cluster(id: string): Cluster | undefined { return this.ws.clusters.find((c) => c.id === id); }
  group(id: string): Group | undefined { return (this.ws.groups ?? []).find((g) => g.id === id); }
  /** Sessions of a cluster; `null` = sessions in no cluster (any group). */
  sessionsIn(clusterId: string | null) { return this.ws.sessions.filter((s) => (s.clusterId ?? null) === clusterId); }
  /** Clusters filed under a group (`null` = not in any group). */
  clustersIn(groupId: string | null) { return this.ws.clusters.filter((c) => (c.groupId ?? null) === groupId); }
  /** Sessions directly in a group, outside any cluster (`null` = top level). */
  looseIn(groupId: string | null) { return this.ws.sessions.filter((s) => !s.clusterId && (s.groupId ?? null) === groupId); }
  /** Group a session belongs to, directly or through its cluster. */
  groupOf(s: SessionSpec): string | null { return s.clusterId ? this.cluster(s.clusterId)?.groupId ?? null : s.groupId ?? null; }
  /** Every session in a group, its clusters' sessions included, in sidebar order. */
  sessionsInGroup(groupId: string) {
    return [...this.clustersIn(groupId).flatMap((c) => this.sessionsIn(c.id)), ...this.looseIn(groupId)];
  }
  status(id: string): StatusInfo {
    return this.snap.statuses[id] ?? { status: "stopped", detail: null, exitCode: null, since: 0, running: false, hookDriven: false };
  }

  /** Sessions currently on screen for the active view. */
  visibleSessions(): string[] {
    const v = this.ws.ui.view;
    if (!v) return [];
    if (v.kind === "session") return this.session(v.id) ? [v.id] : [];
    if (v.kind === "group") return this.sessionsInGroup(v.id).map((s) => s.id);
    return this.sessionsIn(v.id).map((s) => s.id);
  }

  setView(view: ViewRef | null) {
    this.ws.ui.view = view;
    for (const id of this.visibleSessions()) this.attention.delete(id);
    if (view?.kind === "session") this.focused = view.id;
    api.setUi(this.ws.ui);
    this.emit();
  }

  saveUi() { api.setUi(this.ws.ui); }
}

export const store = new Store();
