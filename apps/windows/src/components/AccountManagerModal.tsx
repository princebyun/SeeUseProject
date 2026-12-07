import {
  Cpu,
  Download,
  Globe,
  KeyRound,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { useState } from "react";
import {
  addClaudeSessionAccount,
  connectAntigravityAccount,
  deleteAccount,
  importClaudeCliAccount,
  importGeminiCliAccount,
  openClaudeWebviewLogin,
  startGeminiPkceLogin,
  updateAccountMetadata,
  type AntigravityDetection,
  type DetectedCliCredentials,
  type PricingCatalogPayload,
} from "../services/tauriBridge";
import type { ProviderAccount } from "../types/models";

interface AccountManagerModalProps {
  open: boolean;
  accounts: ProviderAccount[];
  detectedCli: DetectedCliCredentials;
  antigravityDetection: AntigravityDetection;
  catalog: PricingCatalogPayload | null;
  initialEditingAccount?: ProviderAccount | null;
  onChanged: () => Promise<void>;
  onClose: () => void;
}

export function AccountManagerModal({
  open,
  accounts,
  detectedCli,
  antigravityDetection,
  catalog,
  initialEditingAccount,
  onChanged,
  onClose,
}: AccountManagerModalProps) {
  const [alias, setAlias] = useState("Personal");
  const [sessionKey, setSessionKey] = useState("");
  const [planPreset, setPlanPreset] = useState("claude_max_5x");
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [editId, setEditId] = useState<string | null>(
    initialEditingAccount?.accountId ?? null,
  );
  const [editAlias, setEditAlias] = useState(
    initialEditingAccount?.alias ?? "",
  );
  const [editMonthlyUsd, setEditMonthlyUsd] = useState(
    String(initialEditingAccount?.monthlySubscriptionUsd ?? 20),
  );
  const [editPlanLabel, setEditPlanLabel] = useState(
    initialEditingAccount?.planLabel ?? "",
  );

  if (!open) return null;

  const presets = catalog?.subscriptionPresets ?? [];

  const runAction = async (fn: () => Promise<void>) => {
    setBusy(true);
    setStatusMessage(null);
    try {
      await fn();
      await onChanged();
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleAddSessionKey = async (e: React.FormEvent) => {
    e.preventDefault();
    const chosen = presets.find((p) => p.id === planPreset);
    await runAction(async () => {
      await addClaudeSessionAccount({
        alias,
        sessionKey,
        planLabel: chosen?.label ?? "Claude Pro",
        monthlySubscriptionUsd: chosen?.monthlyUsd ?? 20,
      });
      setSessionKey("");
      setStatusMessage("Claude 웹 세션 계정이 Windows 자격 증명 관리자에 암호화 저장되었습니다.");
    });
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4 backdrop-blur-sm">
      <div className="flex max-h-[90vh] w-full max-w-2xl flex-col rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
          <div>
            <h2 className="text-base font-semibold text-white">
              다중 계정 연동 관리 (Windows Credential Manager 암호화)
            </h2>
            <p className="text-xs text-slate-400">
              Claude와 Gemini 계정은 완전히 독립 분리되며 Personal · Work 등 복수 계정을 등록할 수 있습니다.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-5 overflow-y-auto p-5">
          {statusMessage && (
            <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs text-emerald-300">
              {statusMessage}
            </div>
          )}

          {/* 1. Local CLI & Antigravity Auto-Discovery */}
          {(antigravityDetection.installed ||
            antigravityDetection.running ||
            detectedCli.claudeCliFound ||
            detectedCli.geminiCliFound) && (
            <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/70 p-4">
              <div className="text-xs font-semibold text-slate-200">
                자동 감지된 PC 로컬 AI 도구 (비밀값 저장 없음)
              </div>
              <div className="flex flex-wrap gap-2">
                {(antigravityDetection.installed ||
                  antigravityDetection.running) && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      runAction(async () => {
                        await connectAntigravityAccount("Antigravity");
                        setStatusMessage(
                          antigravityDetection.running
                            ? "로컬 Antigravity Gemini 사용량 연결이 완료되었습니다."
                            : "Antigravity 연결이 등록되었습니다. Antigravity를 실행하면 자동으로 갱신됩니다.",
                        );
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/15 px-3 py-2 text-xs font-medium text-emerald-200 hover:bg-emerald-500/25 disabled:opacity-50"
                  >
                    <Cpu className="h-3.5 w-3.5" />
                    <span>
                      Antigravity 사용량 연결 (
                      {antigravityDetection.running
                        ? `실행 중${antigravityDetection.lsVersion ? ` · v${antigravityDetection.lsVersion}` : ""}`
                        : "설치됨"}
                      )
                    </span>
                  </button>
                )}

                {detectedCli.claudeCliFound && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      runAction(async () => {
                        await importClaudeCliAccount("Claude CLI");
                        setStatusMessage("~/.claude/.credentials.json 계정을 가져왔습니다.");
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-xl border border-orange-500/30 bg-orange-500/15 px-3 py-2 text-xs font-medium text-orange-200 hover:bg-orange-500/25"
                  >
                    <Download className="h-3.5 w-3.5" />
                    <span>
                      Claude Code 계정 가져오기 (
                      {detectedCli.claudeSubscriptionType ?? "Pro/Max"})
                    </span>
                  </button>
                )}

                {detectedCli.geminiCliFound && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      runAction(async () => {
                        await importGeminiCliAccount("Gemini CLI");
                        setStatusMessage("~/.gemini/oauth_creds.json 계정을 가져왔습니다.");
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-xl border border-sky-500/30 bg-sky-500/15 px-3 py-2 text-xs font-medium text-sky-200 hover:bg-sky-500/25"
                  >
                    <Download className="h-3.5 w-3.5" />
                    <span>Gemini CLI 계정 가져오기</span>
                  </button>
                )}
              </div>
            </div>
          )}

          {/* 2. Manual Multi-Account Onboarding */}
          <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/70 p-4">
            <div className="text-xs font-semibold text-slate-200">
              새 계정 직접 추가 (별칭 지정)
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="space-y-1">
                <span className="text-[11px] text-slate-400">
                  계정 별칭 (예: Personal, Work)
                </span>
                <input
                  type="text"
                  value={alias}
                  onChange={(e) => setAlias(e.target.value)}
                  placeholder="Personal"
                  className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-white"
                />
              </label>

              <label className="space-y-1">
                <span className="text-[11px] text-slate-400">
                  구독 요금제 (ROI 계산용)
                </span>
                <select
                  value={planPreset}
                  onChange={(e) => setPlanPreset(e.target.value)}
                  className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-white"
                >
                  {presets.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.label} (${p.monthlyUsd}/mo)
                    </option>
                  ))}
                </select>
              </label>
            </div>

            <div className="flex flex-wrap gap-2 pt-1">
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  runAction(async () => {
                    await openClaudeWebviewLogin(alias);
                    setStatusMessage(
                      "독립 Claude 로그인 창이 열렸습니다. 로그인 완료 시 자동으로 연결됩니다.",
                    );
                  })
                }
                className="inline-flex items-center gap-1.5 rounded-xl bg-orange-500 px-3.5 py-2 text-xs font-semibold text-slate-950 hover:bg-orange-400 disabled:opacity-50"
              >
                <Globe className="h-3.5 w-3.5" />
                <span>Claude 내장 WebView 로그인</span>
              </button>

              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  runAction(async () => {
                    await startGeminiPkceLogin(alias);
                    setStatusMessage("Google OAuth 2.0 PKCE 계정 연결이 완료되었습니다.");
                  })
                }
                className="inline-flex items-center gap-1.5 rounded-xl bg-sky-400 px-3.5 py-2 text-xs font-semibold text-slate-950 hover:bg-sky-300 disabled:opacity-50"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Gemini 브라우저 OAuth PKCE 로그인</span>
              </button>
            </div>

            {/* Direct Claude sessionKey input */}
            <form
              onSubmit={handleAddSessionKey}
              className="mt-2 flex flex-col gap-2 border-t border-slate-800/80 pt-3 sm:flex-row"
            >
              <div className="relative flex-1">
                <KeyRound className="pointer-events-none absolute top-2.5 left-3 h-3.5 w-3.5 text-slate-500" />
                <input
                  type="password"
                  value={sessionKey}
                  onChange={(e) => setSessionKey(e.target.value)}
                  placeholder="또는 claude.ai sessionKey 쿠키 직접 입력 (429 우회 권장)"
                  className="w-full rounded-xl border border-slate-700 bg-slate-900 py-2 pr-3 pl-8 text-xs text-white"
                />
              </div>
              <button
                type="submit"
                disabled={busy || !sessionKey.trim()}
                className="rounded-xl border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-700 disabled:opacity-40"
              >
                세션키 등록
              </button>
            </form>
          </div>

          {/* 3. Registered Accounts List */}
          <div className="space-y-2">
            <div className="text-xs font-semibold text-slate-200">
              등록된 계정 ({accounts.length})
            </div>
            {accounts.length === 0 ? (
              <p className="rounded-xl border border-dashed border-slate-800 py-4 text-center text-xs text-slate-500">
                등록된 계정이 없습니다. 위 버튼으로 Claude 또는 Gemini 계정을 연결해 주세요.
              </p>
            ) : (
              accounts.map((acct) => {
                const isEditing = editId === acct.accountId;
                return (
                  <div
                    key={acct.accountId}
                    className="rounded-xl border border-slate-800 bg-slate-950/60 p-3 text-xs"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2">
                        <span className="font-semibold uppercase text-slate-400">
                          {acct.provider}
                        </span>
                        <span className="font-semibold text-white">
                          {acct.alias}
                        </span>
                        <span className="text-slate-500">
                          (${acct.monthlySubscriptionUsd}/mo)
                        </span>
                      </div>

                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            if (isEditing) {
                              setEditId(null);
                            } else {
                              setEditId(acct.accountId);
                              setEditAlias(acct.alias);
                              setEditPlanLabel(acct.planLabel ?? "");
                              setEditMonthlyUsd(
                                String(acct.monthlySubscriptionUsd),
                              );
                            }
                          }}
                          className="rounded-lg border border-slate-700 px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-800"
                        >
                          {isEditing ? "닫기" : "편집"}
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            runAction(async () => {
                              await deleteAccount(acct.accountId);
                            })
                          }
                          title="계정 및 암호화된 인증 정보 삭제"
                          className="rounded-lg p-1.5 text-rose-400 hover:bg-rose-500/15"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>

                    {isEditing && (
                      <div className="mt-3 grid grid-cols-1 gap-2 border-t border-slate-800 pt-3 sm:grid-cols-4">
                        <input
                          type="text"
                          value={editAlias}
                          onChange={(e) => setEditAlias(e.target.value)}
                          placeholder="별칭"
                          className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-white"
                        />
                        <input
                          type="text"
                          value={editPlanLabel}
                          onChange={(e) => setEditPlanLabel(e.target.value)}
                          placeholder="요금제 라벨"
                          className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-white"
                        />
                        <input
                          type="number"
                          step="0.01"
                          value={editMonthlyUsd}
                          onChange={(e) => setEditMonthlyUsd(e.target.value)}
                          placeholder="월 구독료($)"
                          className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 tabular-nums text-white"
                        />
                        <button
                          type="button"
                          onClick={() =>
                            runAction(async () => {
                              await updateAccountMetadata({
                                accountId: acct.accountId,
                                alias: editAlias,
                                planLabel: editPlanLabel || null,
                                monthlySubscriptionUsd:
                                  Number(editMonthlyUsd) || 0,
                                enabled: acct.enabled,
                                organizationId: acct.organizationId ?? null,
                              });
                              setEditId(null);
                            })
                          }
                          className="rounded-lg bg-emerald-500 px-3 py-1.5 font-semibold text-slate-950 hover:bg-emerald-400"
                        >
                          저장
                        </button>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
