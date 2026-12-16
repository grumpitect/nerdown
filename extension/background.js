// Sends Chrome downloads to the Nerdown app. The app is started if it is closed.
// Chrome's own download is cancelled only after the app has accepted the link,
// so if Nerdown is missing or refuses, Chrome simply downloads the file itself.

const HOST = "dev.nerdown.host";

async function enabled() {
  const { on } = await chrome.storage.local.get("on");
  return on !== false;
}

// Chrome opens its download bubble the instant a download starts, before this extension can cancel it,
// and a cancelled download leaves an empty bubble ("shadow") under the toolbar button until the user clicks away.
// So while the extension is on, Chrome's download pop-up is switched off. A download that Nerdown does not take
// (the app is missing, the link is not a web link) turns it back on until that download ends, so it stays visible.
const kept = new Set();

async function applyUi() {
  try {
    await chrome.downloads.setUiOptions({ enabled: kept.size > 0 || !(await enabled()) });
  } catch (_) {
    // Another extension holds the setting, or this Chrome is too old: nothing more to do.
  }
}

async function keepInChrome(item) {
  kept.add(item.id);
  await applyUi();
  const name = (item.filename || "").split(/[\\/]/).pop() || item.url;
  chrome.notifications.create({
    type: "basic",
    iconUrl: "icons/icon-128.png",
    title: "Kept in Chrome",
    message: `Nerdown did not take ${name}, so Chrome is downloading it.`,
  });
}

chrome.downloads.onChanged.addListener((delta) => {
  if (kept.has(delta.id) && delta.state && delta.state.current !== "in_progress") {
    kept.delete(delta.id);
    applyUi();
  }
});

// Promise wrapper for a chrome.downloads call; errors (for example "already finished") are ignored.
function dl(fn, ...args) {
  return new Promise((resolve) => {
    fn.call(chrome.downloads, ...args, (result) => {
      void chrome.runtime.lastError;
      resolve(result);
    });
  });
}

// Remove Chrome's own copy once the app has taken the link. A small file can finish before the app answers, so
// cancelling is not enough: the finished file is deleted too, or the same download would exist twice.
async function dropFromChrome(id) {
  await dl(chrome.downloads.cancel, id);
  const [d] = (await dl(chrome.downloads.search, { id })) || [];
  if (d && d.state === "complete" && d.exists !== false) await dl(chrome.downloads.removeFile, id);
  await dl(chrome.downloads.erase, { id });
}

async function badge() {
  const on = await enabled();
  await chrome.action.setBadgeText({ text: on ? "" : "off" });
  await chrome.action.setBadgeBackgroundColor({ color: "#888888" });
  await applyUi();
}

function sendToApp(url, referrer, cookies) {
  return new Promise((resolve) => {
    chrome.runtime.sendNativeMessage(
      HOST,
      { url, referrer: referrer || null, cookies: cookies || null, user_agent: navigator.userAgent },
      (reply) => resolve(!chrome.runtime.lastError && !!reply && reply.ok === true),
    );
  });
}

async function cookieHeader(url) {
  try {
    const list = await chrome.cookies.getAll({ url });
    return list.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch (_) {
    return "";
  }
}

chrome.downloads.onCreated.addListener(async (item) => {
  if (!(await enabled())) return;
  const url = item.finalUrl || item.url;
  // Only plain web links can be fetched by the app. Not blob:, data: or file:.
  if (!/^https?:\/\//i.test(url) || item.byExtensionId) {
    await keepInChrome(item);
    return;
  }
  if (item.state !== "in_progress") return;
  // Hold Chrome's own copy still while the app is asked, so a small file cannot finish first.
  await dl(chrome.downloads.pause, item.id);
  const ok = await sendToApp(url, item.referrer, await cookieHeader(url));
  if (ok) {
    await dropFromChrome(item.id);
  } else {
    await dl(chrome.downloads.resume, item.id);
    await keepInChrome(item);
  }
});

chrome.action.onClicked.addListener(async () => {
  await chrome.storage.local.set({ on: !(await enabled()) });
  await badge();
});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: "nerdown-link", title: "Download with Nerdown", contexts: ["link"] });
  badge();
});
chrome.runtime.onStartup.addListener(badge);

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== "nerdown-link" || !info.linkUrl) return;
  await sendToApp(info.linkUrl, tab && tab.url, await cookieHeader(info.linkUrl));
});

applyUi();
