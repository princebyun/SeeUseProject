/** "Try again" inside a rose `NoticeBanner`. */
export function RetryButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="ml-2 rounded-lg border border-rose-400/50 px-2 py-0.5 font-semibold hover:bg-rose-500/20"
    >
      다시 시도
    </button>
  );
}
