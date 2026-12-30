import { useCallback, useEffect, useState } from "react";
import { toErrorMessage } from "../core/errors";
import {
  listClaudeOrganizations,
  selectClaudeOrganization,
} from "../services/tauriBridge";
import type { ClaudeOrganizationOption, ProviderAccount } from "../types/models";
import { Modal } from "./ui/Modal";
import { NoticeBanner } from "./ui/NoticeBanner";

interface OrganizationModalProps {
  account: ProviderAccount;
  onClose: () => void;
}

/** Chooses which organization of a claude.ai login the account shows (T23.5). */
export function OrganizationModal({ account, onClose }: OrganizationModalProps) {
  const { accountId } = account;
  const [organizations, setOrganizations] = useState<ClaudeOrganizationOption[] | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    setError(null);
    try {
      setOrganizations(await listClaudeOrganizations(accountId));
    } catch (err) {
      setError(toErrorMessage(err));
    }
  }, [accountId]);

  useEffect(() => {
    void load();
  }, [load]);

  const choose = async (organization: ClaudeOrganizationOption) => {
    setSaving(true);
    setError(null);
    try {
      await selectClaudeOrganization(accountId, organization);
      onClose();
    } catch (err) {
      setError(toErrorMessage(err));
      setSaving(false);
    }
  };

  return (
    <Modal
      open
      onClose={onClose}
      title="조직 선택"
      subtitle={`'${account.alias}' 계정에 한도를 표시할 Claude 조직을 고르세요.`}
    >
      <div className="space-y-2 overflow-y-auto p-5 text-xs">
        {error && (
          <NoticeBanner tone="rose" role="alert" testId="organization-error">
            {error}
            {!organizations && (
              <button
                type="button"
                onClick={() => void load()}
                className="ml-2 rounded-lg border border-rose-400/50 px-2 py-0.5 font-semibold hover:bg-rose-500/20"
              >
                다시 시도
              </button>
            )}
          </NoticeBanner>
        )}
        {!organizations && !error && (
          <p role="status" className="py-4 text-center text-slate-400">
            조직 목록을 불러오는 중입니다...
          </p>
        )}
        {organizations?.length === 0 && (
          <p className="py-4 text-center text-slate-400">
            이 로그인에 연결된 조직이 없습니다.
          </p>
        )}
        {organizations?.map((org) => {
          const isCurrent = org.id === account.organizationId;
          return (
            <button
              key={org.id}
              type="button"
              data-testid={`organization-${org.id}`}
              aria-current={isCurrent}
              disabled={saving || isCurrent}
              onClick={() => void choose(org)}
              className={`flex w-full items-center justify-between gap-3 rounded-xl border px-4 py-3 text-left transition ${
                isCurrent
                  ? "border-emerald-500/40 bg-emerald-500/10"
                  : "border-slate-800 bg-slate-950/60 hover:border-slate-600 disabled:opacity-50"
              }`}
            >
              <span className="min-w-0">
                <span className="block truncate text-sm font-medium text-white">
                  {org.name || "이름 없는 조직"}
                </span>
                {org.planLabel && (
                  <span className="text-slate-400">{org.planLabel}</span>
                )}
              </span>
              {isCurrent && (
                <span className="shrink-0 font-semibold text-emerald-300">표시 중</span>
              )}
            </button>
          );
        })}
      </div>
    </Modal>
  );
}
