import { useEffect, useState } from "react";
import { Film, ImageOff, Tv } from "lucide-react";
import { Card } from "../ui";
import { formatNumber } from "../../lib/format";
import type { MediaIdentity, MediaPoster } from "../../types/metadata";

/**
 * کارت عنوان + پوستر در سمت راست UI پردازش (RTL: اولین ستون).
 * عنوان از نام فایل می‌آید و پیش از آماده‌شدن پوستر دیده می‌شود؛ نبود پوستر
 * آنلاین/آفلاین با جایگزین گرافیکی و پیام کوتاه مدیریت می‌شود.
 */
export function MediaIdentityCard({
  identity,
  poster,
  loadingPoster = false,
}: {
  identity: MediaIdentity;
  poster: MediaPoster | null;
  loadingPoster?: boolean;
}) {
  const imageUrl = poster?.available
    ? poster.posterDataUrl
    : identity.posterDataUrl;
  const [imageFailed, setImageFailed] = useState(false);

  useEffect(() => {
    setImageFailed(false);
  }, [imageUrl]);

  const showImage = Boolean(imageUrl && !imageFailed);
  const kindLabel =
    identity.kind === "series"
      ? "سریال"
      : identity.kind === "movie"
        ? "فیلم"
        : "رسانه";

  const metaParts: string[] = [];
  if (identity.year) metaParts.push(String(identity.year));
  if (identity.kind === "series") {
    if (identity.season) metaParts.push(`فصل ${formatNumber(identity.season)}`);
    if (identity.episodeCount > 1) {
      if (
        identity.episodeMin !== undefined &&
        identity.episodeMax !== undefined &&
        identity.episodeMin !== identity.episodeMax
      ) {
        metaParts.push(
          `قسمت ${formatNumber(identity.episodeMin)} تا ${formatNumber(identity.episodeMax)}`,
        );
      } else {
        metaParts.push(`${formatNumber(identity.episodeCount)} قسمت`);
      }
    }
  } else if (identity.episodeCount > 1) {
    metaParts.push(`${formatNumber(identity.episodeCount)} فایل`);
  }

  const fallbackMessage = poster?.message;

  return (
    <aside
      data-testid="media-identity-card"
      className="w-full max-w-[220px] shrink-0 self-center lg:sticky lg:top-4 lg:w-56 lg:max-w-none lg:self-start xl:w-60"
      aria-label="عنوان و پوستر"
    >
      <Card className="space-y-3 p-3 sm:p-3.5">
        <div className="relative aspect-[2/3] w-full overflow-hidden rounded-lg border border-line bg-surface-2">
          {showImage && imageUrl ? (
            <img
              data-testid="media-poster-image"
              src={imageUrl}
              alt={`پوستر ${identity.title}`}
              className="size-full object-cover"
              onError={() => setImageFailed(true)}
            />
          ) : (
            <div
              data-testid="media-poster-fallback"
              aria-label="پوستر در دسترس نیست"
              className="flex size-full flex-col items-center justify-center gap-2 bg-[radial-gradient(120%_120%_at_20%_0%,rgba(16,185,129,0.22),transparent_55%),linear-gradient(160deg,rgba(39,39,42,0.9),rgba(9,9,11,0.95))] px-3 text-center"
            >
              {identity.kind === "series" ? (
                <Tv className="size-7 text-accent-strong/80" aria-hidden />
              ) : (
                <Film className="size-7 text-accent-strong/80" aria-hidden />
              )}
              <span className="line-clamp-2 text-[11px] font-semibold leading-5 text-ink-2">
                {identity.title}
              </span>
              <span className="inline-flex items-center gap-1 text-[9px] text-ink-3">
                {loadingPoster ? (
                  <>
                    <span className="size-1.5 animate-pulse rounded-full bg-accent" />
                    در حال یافتن پوستر…
                  </>
                ) : (
                  <>
                    <ImageOff className="size-2.5" aria-hidden />
                    پوستر در دسترس نیست
                  </>
                )}
              </span>
            </div>
          )}
        </div>
        <div className="min-w-0 space-y-1 text-center">
          <div className="text-[11px] font-medium text-accent-strong/90">
            {kindLabel}
          </div>
          <h2
            data-testid="media-title"
            dir="auto"
            title={identity.title}
            className="line-clamp-2 break-words text-[15px] font-bold leading-6 text-ink-1"
          >
            {identity.title}
          </h2>
          {metaParts.length > 0 && (
            <p
              data-testid="media-meta"
              dir="auto"
              className="truncate text-[11px] text-ink-3"
              title={metaParts.join(" · ")}
            >
              {metaParts.join(" · ")}
            </p>
          )}
          {poster && !poster.available && fallbackMessage && (
            <p
              data-testid="media-poster-fallback-message"
              title={fallbackMessage}
              className="line-clamp-3 text-[10px] leading-4 text-ink-3/80"
            >
              {fallbackMessage}
            </p>
          )}
        </div>
      </Card>
    </aside>
  );
}
