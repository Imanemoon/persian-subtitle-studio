import { ExternalLink } from "lucide-react";
import { Button, Modal } from "../ui";
import SubtitlePreviewPlayer from "./SubtitlePreviewPlayer";
import { api } from "../../lib/api";
import { isHardSubItem } from "../../lib/appearance";
import { existingSubtitlePath } from "../../lib/results";
import type { SubtitleAppearance } from "../../types";
import type { PipelineItemSnapshot } from "../../types/pipeline";

function subtitleHintFor(item: PipelineItemSnapshot): string | null {
  const outcome = item.outcome;
  if (!outcome) return existingSubtitlePath(item);
  switch (outcome.kind) {
    case "synced":
    case "subtitleImported":
      return outcome.outputPath;
    case "alreadySynced":
      return existingSubtitlePath(item) ?? item.placedPath ?? null;
    case "softSubbed":
      return null;
    case "hardsubbed":
      return null;
    default:
      return existingSubtitlePath(item);
  }
}

/**
 * پخش معمولی ویدیو با همان هستهٔ داخلی ویرایشگر ظاهر (HTML5 + JASSUB):
 * - ویدیوهای دارای زیرنویس متنی/داخلی با رندر واقعی ASS/SRT پخش می‌شوند.
 * - ویدیوهای هاردساب بدون JASSUB و با زیرنویس حک‌شده در تصویر پخش می‌شوند.
 * - در صورت ناسازگاری کدک/کانتینر، پیام روشن و پخش‌کنندهٔ بیرونی جایگزین است.
 */
export function VideoPlayerModal({
  open,
  item,
  appearance,
  onClose,
}: {
  open: boolean;
  item: PipelineItemSnapshot | null;
  appearance: SubtitleAppearance;
  onClose: () => void;
}) {
  const hardsub = item ? isHardSubItem(item) : false;
  return (
    <Modal
      open={open && item !== null}
      title={item ? `پخش ${item.videoFileName}` : "پخش ویدیو"}
      wide
      extraWide
      onClose={onClose}
      footer={
        item ? (
          <Button
            type="button"
            variant="ghost"
            className="h-9 px-3 text-xs"
            onClick={() => void api.playVideo(item.videoPath).catch(() => {})}
          >
            <ExternalLink className="size-3.5" aria-hidden />
            باز کردن در پخش‌کنندهٔ بیرونی
          </Button>
        ) : undefined
      }
    >
      {item && (
        <div data-testid="internal-player-modal" className="space-y-3">
          <SubtitlePreviewPlayer
            key={item.videoPath}
            videoPath={item.videoPath}
            subtitlePath={subtitleHintFor(item)}
            appearance={appearance}
            subtitleEnabled={!hardsub}
            onOpenExternal={() => {
              void api.playVideo(item.videoPath).catch(() => {});
            }}
          />
          <p className="mx-auto w-full max-w-4xl text-[10px] leading-5 text-ink-3">
            {hardsub
              ? "زیرنویس این ویدیو داخل تصویر حک شده است و همان‌طور پخش می‌شود."
              : "پخش داخلی روی همین دستگاه انجام می‌شود؛ اگر فرمت پشتیبانی نشود، پخش‌کنندهٔ بیرونی در دسترس است."}
          </p>
        </div>
      )}
    </Modal>
  );
}
