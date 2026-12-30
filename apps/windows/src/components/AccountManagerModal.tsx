import { Cpu, Download, Globe, KeyRound, Trash2 } from "lucide-react";
import { useState, type FormEvent } from "react";
import { formatPlainUsd } from "../core/formatTokens";
import { useAsyncAction } from "../hooks/useAsyncAction";
import {
  addClaudeSessionAccount,
  connectAntigravityAccount,
  deleteAccount,
  importClaudeCliAccount,
  importGeminiCliAccount,
  openClaudeWebviewLogin,
  updateAccountMetadata,
  type AntigravityDetection,
  type DetectedCliCredentials,
  type PricingCatalogPayload,
} from "../services/tauriBridge";
import type { ProviderAccount } from "../types/models";
import { Modal } from "./ui/Modal";
import { NoticeBanner } from "./ui/NoticeBanner";
import { isDeprecatedAuth } from "./ui/ProviderMeta";

/** Select value for "let the first successful poll find the plan". */
const AUTO_DETECT_PLAN = "auto";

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

function AccountManagerModalContent({
  accounts,
  detectedCli,
  antigravityDetection,
  catalog,
  initialEditingAccount,
  onChanged,
  onClose,
}: Omit<AccountManagerModalProps, "open">) {
  const [alias, setAlias] = useState("Personal");
  const [sessionKey, setSessionKey] = useState("");
  const [planPreset, setPlanPreset] = useState(AUTO_DETECT_PLAN);
  const { busy, status, run } = useAsyncAction();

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

  const [renewedSessionKey, setRenewedSessionKey] = useState("");

  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const presets = (catalog?.subscriptionPresets ?? []).filter(
    (p) => p.provider === "claude" && !p.isPlaceholder,
  );
  const chosenPreset = presets.find((p) => p.id === planPreset);

  const runWithReload = (fn: () => Promise<string | void>) =>
    run(async () => {
      const msg = await fn();
      await onChanged();
      return msg;
    });

  const handleAddSessionKey = async (e: FormEvent) => {
    e.preventDefault();
    await runWithReload(async () => {
      await addClaudeSessionAccount({
        alias,
        sessionKey,
        planLabel: chosenPreset?.label ?? null,
        monthlySubscriptionUsd: chosenPreset?.monthlyUsd ?? null,
      });
      setSessionKey("");
      return "Claude 웹 세션 계정이 Windows 자격 증명 관리자에 암호화 저장되었습니다.";
    });
  };

  return (
    <Modal
      open
      onClose={onClose}
      maxHeightClass="max-h-[90vh]"
      title="다중 계정 연동 관리 (Windows Credential Manager 암호화)"
      subtitle="Claude와 Gemini 계정은 완전히 독립 분리되며 Personal · Work 등 복수 계정을 등록할 수 있습니다."
    >
      <div className="space-y-5 overflow-y-auto p-5">
        {status && (
          <NoticeBanner
            tone={status.tone === "error" ? "rose" : "emerald"}
            testId="account-modal-status"
            className="px-3.5 py-2.5"
          >
            {status.text}
          </NoticeBanner>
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
                    void runWithReload(async () => {
                      await connectAntigravityAccount("Antigravity");
                      return antigravityDetection.running
                        ? "로컬 Antigravity Gemini 사용량 연결이 완료되었습니다."
                        : "Antigravity 연결이 등록되었습니다. Antigravity를 실행하면 자동으로 갱신됩니다.";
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
                    void runWithReload(async () => {
                      await importClaudeCliAccount("Claude CLI");
                      return "~/.claude/.credentials.json 읽기 전용 연결이 완료되었습니다.";
                    })
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl border border-orange-500/30 bg-orange-500/15 px-3 py-2 text-xs font-medium text-orange-200 hover:bg-orange-500/25"
                >
                  <Download className="h-3.5 w-3.5" />
                  <span>
                    Claude Code 읽기 전용 연결 (
                    {detectedCli.claudeSubscriptionType ?? "Pro/Max"})
                  </span>
                </button>
              )}

              {detectedCli.geminiCliFound && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    void runWithReload(async () => {
                      await importGeminiCliAccount("Gemini CLI");
                      return "~/.gemini/oauth_creds.json 읽기 전용 연결이 완료되었습니다.";
                    })
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl border border-sky-500/30 bg-sky-500/15 px-3 py-2 text-xs font-medium text-sky-200 hover:bg-sky-500/25"
                >
                  <Download className="h-3.5 w-3.5" />
                  <span>Gemini CLI 읽기 전용 연결</span>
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
                Claude 구독 요금제 (ROI 계산용)
              </span>
              <select
                data-testid="claude-plan-preset-select"
                value={chosenPreset?.id ?? AUTO_DETECT_PLAN}
                onChange={(e) => setPlanPreset(e.target.value)}
                className="w-full rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-white"
              >
                <option value={AUTO_DETECT_PLAN}>
                  자동 감지 (연결 후 확인)
                </option>
                {presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label} ({formatPlainUsd(p.monthlyUsd)}/mo)
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="flex flex-wrap gap-2 pt-1">
            <button
              type="button"
              data-testid="claude-webview-login-btn"
              disabled={busy}
              onClick={() =>
                void runWithReload(async () => {
                  await openClaudeWebviewLogin(alias, chosenPreset?.id);
                  return "독립 Claude 로그인 창이 열렸습니다. 로그인 완료 시 자동으로 연결됩니다.";
                })
              }
              className="inline-flex items-center gap-1.5 rounded-xl bg-orange-500 px-3.5 py-2 text-xs font-semibold text-slate-950 hover:bg-orange-400 disabled:opacity-50"
            >
              <Globe className="h-3.5 w-3.5" />
              <span>Claude 내장 WebView 로그인</span>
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
                      {isDeprecatedAuth(acct.authMethod) && (
                        <span className="rounded bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-medium text-rose-300">
                          지원 종료 — 삭제 권장
                        </span>
                      )}
                      <span className="text-slate-500">
                        ({formatPlainUsd(acct.monthlySubscriptionUsd)}/mo)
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
                            setRenewedSessionKey("");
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
                        data-testid={`delete-account-${acct.accountId}`}
                        disabled={busy}
                        onClick={() => setConfirmDeleteId(acct.accountId)}
                        title="계정 및 암호화된 인증 정보 삭제"
                        className="rounded-lg p-1.5 text-rose-400 hover:bg-rose-500/15 disabled:opacity-50"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  {confirmDeleteId === acct.accountId && (
                    <div
                      role="alert"
                      data-testid={`confirm-delete-row-${acct.accountId}`}
                      className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2"
                    >
                      <span className="text-rose-200">
                        &lsquo;{acct.alias}&rsquo; 계정을 삭제할까요? 저장된 인증
                        정보도 함께 삭제되며 되돌릴 수 없습니다.
                      </span>
                      <div className="flex gap-1.5">
                        <button
                          type="button"
                          data-testid="confirm-delete-cancel"
                          disabled={busy}
                          onClick={() => setConfirmDeleteId(null)}
                          className="rounded-lg border border-slate-700 px-2.5 py-1 text-[11px] text-slate-300 hover:bg-slate-800 disabled:opacity-50"
                        >
                          취소
                        </button>
                        <button
                          type="button"
                          data-testid="confirm-delete-submit"
                          disabled={busy}
                          onClick={() =>
                            void runWithReload(async () => {
                              await deleteAccount(acct.accountId);
                              setConfirmDeleteId(null);
                            })
                          }
                          className="rounded-lg bg-rose-500 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-rose-400 disabled:opacity-50"
                        >
                          삭제
                        </button>
                      </div>
                    </div>
                  )}

                  {isEditing && (
                    <div
                      data-testid={`account-edit-row-${acct.accountId}`}
                      className="mt-3 grid grid-cols-1 gap-2 border-t border-slate-800 pt-3 sm:grid-cols-4"
                    >
                      <input
                        type="text"
                        data-testid="edit-account-alias"
                        value={editAlias}
                        onChange={(e) => setEditAlias(e.target.value)}
                        placeholder="별칭"
                        className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-white"
                      />
                      <input
                        type="text"
                        data-testid="edit-account-plan"
                        value={editPlanLabel}
                        onChange={(e) => setEditPlanLabel(e.target.value)}
                        placeholder="요금제 라벨"
                        className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-white"
                      />
                      <input
                        type="number"
                        step="0.01"
                        data-testid="edit-account-usd"
                        value={editMonthlyUsd}
                        onChange={(e) => setEditMonthlyUsd(e.target.value)}
                        placeholder="월 구독료($)"
                        className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 tabular-nums text-white"
                      />
                      <button
                        type="button"
                        onClick={() =>
                          void runWithReload(async () => {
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

                  {isEditing && acct.authMethod === "web_session" && (
                    <form
                      data-testid={`account-relogin-row-${acct.accountId}`}
                      onSubmit={(e) => {
                        e.preventDefault();
                        void runWithReload(async () => {
                          await addClaudeSessionAccount({
                            accountId: acct.accountId,
                            alias: acct.alias,
                            sessionKey: renewedSessionKey,
                          });
                          setRenewedSessionKey("");
                          return `'${acct.alias}' 세션이 갱신되었습니다.`;
                        });
                      }}
                      className="mt-2 flex flex-col gap-2 sm:flex-row"
                    >
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() =>
                          void run(async () => {
                            await openClaudeWebviewLogin(
                              acct.alias,
                              null,
                              acct.accountId,
                            );
                            return `'${acct.alias}' 로그인 창이 열렸습니다. 로그인하면 이 계정이 바로 갱신됩니다.`;
                          })
                        }
                        className="rounded-lg border border-orange-500/40 px-3 py-1.5 font-semibold text-orange-200 hover:bg-orange-500/15 disabled:opacity-50"
                      >
                        다시 로그인
                      </button>
                      <input
                        type="password"
                        aria-label="새 sessionKey"
                        value={renewedSessionKey}
                        onChange={(e) => setRenewedSessionKey(e.target.value)}
                        placeholder="또는 새 sessionKey 입력"
                        className="flex-1 rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-white"
                      />
                      <button
                        type="submit"
                        disabled={busy || !renewedSessionKey.trim()}
                        className="rounded-lg border border-slate-700 px-3 py-1.5 text-slate-200 hover:bg-slate-800 disabled:opacity-40"
                      >
                        세션키 갱신
                      </button>
                    </form>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
    </Modal>
  );
}

export function AccountManagerModal({
  open,
  ...props
}: AccountManagerModalProps) {
  if (!open) return null;
  return (
    <AccountManagerModalContent
      key={props.initialEditingAccount?.accountId ?? "none"}
      {...props}
    />
  );
}
