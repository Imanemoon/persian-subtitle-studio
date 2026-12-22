import ReactDOM from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import "./index.css";

// منوی راست‌کلیک مرورگر/WebView در کل برنامه غیرفعال است — شامل ورودی‌ها،
// نتایج و پخش‌کننده. تعامل عادی چپ‌کلیک و صفحه‌کلید دست‌نخورده می‌ماند.
window.addEventListener(
  "contextmenu",
  (event) => {
    event.preventDefault();
    event.stopPropagation();
  },
  { capture: true },
);

const container = document.getElementById("root") as HTMLElement;
ReactDOM.createRoot(container).render(
  <ErrorBoundary>
    <App />
  </ErrorBoundary>,
);

// اگر رابط کاربری به هر دلیلی دیرتر mount شد، صفحهٔ راه‌اندازی حداقل پس از
// اولین رنگ‌آمیزی حذف می‌شود تا پنجره هرگز روی صفحهٔ خالی گیر نکند.
const removeBoot = () => {
  document.getElementById("boot")?.remove();
  document.documentElement.dataset.appReady = "true";
};
requestAnimationFrame(() => requestAnimationFrame(removeBoot));
window.setTimeout(removeBoot, 2000);
