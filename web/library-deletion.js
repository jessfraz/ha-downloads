import { dismissOnBackdrop, setButtonBusy } from "./app-kit.js?v=__HA_KIT_ASSET_ID__";

const messages = {
  unsafe_library_folder: "An exclusive folder for this title could not be verified.",
  library_download_active: "This title has pending download activity. Finish or stop it before deleting the title.",
  library_review_changed: "The title or folder changed. Close this review and start a fresh one.",
  permission_denied: "Only an administrator can delete a library title.",
  not_found: "This title is no longer managed by the library.",
};
const states = ["reviewed", "checking_native", "checking_storage", "checking_exclusion", "checking_plex", "complete", "rejected"];
const idPattern = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

function element(tag, text, className) {
  const result = document.createElement(tag);
  if (text) result.textContent = text;
  if (className) result.className = className;
  return result;
}
function textButton(label, className, run) {
  const result = element("button", label, className);
  result.type = "button";
  result.addEventListener("click", run);
  return result;
}
function selectedIdentity(media) {
  return media.kind === "movie" ? { kind: "movie", tmdb_id: media.tmdb_id } : { kind: "series", tvdb_id: media.tvdb_id };
}
function identityKey(media) {
  return `${media.kind}:${media.tmdb_id ?? media.tvdb_id}`;
}
function checkedRecord(value, media, expectedId) {
  if (!value?.identity || identityKey(value.identity) !== identityKey(media) || !idPattern.test(value.id)
    || (expectedId && value.id !== expectedId) || !states.includes(value.state) || typeof value.title !== "string" || typeof value.folder_name !== "string"
    || typeof value.folder_present !== "boolean") {
    throw new Error("Unrecognized deletion receipt");
  }
  return value;
}

function removedFromManager(state) {
  return ["checking_exclusion", "checking_plex", "complete"].includes(state);
}

export function createLibraryDeletion({ api, onChange }) {
  const receipts = new Map();
  const dialog = element("dialog", "", "media-dialog library-deletion-dialog");
  const title = element("h2");
  title.id = "library-deletion-heading";
  const detail = element("p");
  const folder = element("p", "", "library-deletion-folder");
  const explanation = element("p", "", "library-deletion-explanation");
  const status = element("p", "", "library-deletion-status");
  status.setAttribute("role", "status");
  const actions = element("div", "", "library-deletion-actions");
  const cancel = textButton("Cancel", "media-dialog-close", () => dialog.close());
  cancel.autofocus = true;
  const confirm = textButton("Delete from library", "danger", confirmDeletion);
  const refresh = textButton("Refresh status", "media-dialog-close", checkStatus);
  const restart = textButton("Review again", "media-dialog-close", preview);
  actions.append(cancel, restart, refresh, confirm);
  dialog.append(title, detail, folder, explanation, status, actions);
  dialog.setAttribute("aria-labelledby", title.id);
  document.body.append(dialog);

  let media;
  let review;
  let checking = false;
  let reviewedOnServer = false;
  let busy = false;
  let opener;

  function setBusy(value) {
    busy = value;
    cancel.disabled = value;
    for (const control of [confirm, refresh, restart]) setButtonBusy(control, value);
  }
  function render() {
    const manager = media.kind === "series" ? "Sonarr" : "Radarr";
    const terminal = review?.state === "complete" || review?.state === "rejected";
    title.textContent = checking ? "Deletion status" : "Delete from library";
    detail.textContent = review ? [review.title, review.year || null].filter(Boolean).join(" · ") : media.title;
    folder.textContent = review?.folder_present ? `Folder: ${review.folder_name}` : "";
    confirm.hidden = checking || review?.state !== "reviewed";
    refresh.hidden = !checking || !review || terminal;
    restart.hidden = !checking || review?.state !== "reviewed" || !reviewedOnServer;
    cancel.textContent = checking ? "Close" : "Cancel";
    switch (review?.state) {
      case "reviewed":
        if (checking) {
          explanation.textContent = reviewedOnServer ? "No deletion is recorded yet. Refresh the status or start a new review." : "Waiting for Downloads to verify the original deletion.";
        } else {
          const files = media.kind === "series" ? "All seasons, episodes, subtitles, and the title’s folder will be deleted." : "The movie files, subtitles, and the title’s folder will be deleted.";
          explanation.textContent = `Remove this title from ${manager} and Plex. ${review.folder_present ? files : "This title has no library folder."} You can request it again later.`;
        }
        break;
      case "checking_native":
        explanation.textContent = `Waiting for ${manager} to verify removal of this title.`;
        break;
      case "checking_storage":
        explanation.textContent = `${manager} removed the title. Its library folder is still present. Check storage access and the file deletion log in ${manager}.`;
        break;
      case "checking_exclusion":
      case "checking_plex":
        explanation.textContent = `${manager} has removed the title and its folder is gone. Waiting for Plex to verify removal. You can request this title again.`;
        break;
      case "complete":
        explanation.textContent = `This title was removed from ${manager} and Plex. Its library files are gone. You can request it again.`;
        break;
      case "rejected":
        explanation.textContent = `${manager} could not accept the deletion. Review the title again when the manager is available.`;
        break;
      default:
        explanation.textContent = "Checking the title and its library folder…";
    }
  }
  function remember(record) {
    const key = identityKey(media);
    const prior = receipts.get(key);
    review = record;
    if (record.state === "rejected") receipts.delete(key);
    else receipts.set(key, { review: record, upstreamId: prior?.upstreamId ?? media.library.upstream_id, observedAbsent: prior?.observedAbsent ?? false });
    onChange(media, removedFromManager(record.state) && !removedFromManager(prior?.review.state));
  }
  function setStatus(message, tone = "neutral") {
    status.textContent = message;
    status.dataset.tone = tone;
  }
  async function preview() {
    if (busy) return;
    checking = false;
    reviewedOnServer = false;
    review = null;
    setStatus("");
    render();
    setBusy(true);
    try {
      review = checkedRecord(await api("library-deletions/preview", {method: "POST", body: selectedIdentity(media)}), media);
      checking = review.state !== "reviewed";
      if (checking) remember(review);
      else receipts.delete(identityKey(media));
      render();
    } catch (error) {
      explanation.textContent = "";
      setStatus(messages[error.code] || "The title could not be reviewed for deletion.", "warning");
    } finally {
      setBusy(false);
      cancel.focus();
    }
  }
  async function checkStatus() {
    if (busy || !checking || !review) return;
    setBusy(true);
    reviewedOnServer = false;
    setStatus("Checking deletion status…", "info");
    try {
      remember(checkedRecord(await api(`library-deletions/status/${review.id}`), media, review.id));
      reviewedOnServer = review.state === "reviewed";
      setStatus("");
    } catch (error) {
      setStatus(messages[error.code] || "The deletion status is unavailable. Refresh when Downloads is reachable.", "warning");
    } finally {
      render();
      setBusy(false);
      cancel.focus();
    }
  }
  async function confirmDeletion() {
    if (busy || checking || review?.state !== "reviewed") return;
    checking = true;
    remember(review);
    render();
    setBusy(true);
    setStatus("Deleting from library…", "info");
    try {
      remember(checkedRecord(await api(`library-deletions/confirm/${review.id}`, { method: "POST" }), media, review.id));
      setStatus("");
    } catch (error) {
      if (error.code === "library_review_changed" || error.code === "library_download_active") {
        receipts.delete(identityKey(media));
        review = null;
        onChange(media, false);
        setStatus(messages[error.code], "warning");
      } else {
        // A lost response can leave the original request in flight. Only read its receipt.
        setBusy(false);
        await checkStatus();
        return;
      }
    }
    render();
    if (!review) explanation.textContent = "";
    setBusy(false);
    cancel.focus();
  }
  function open(selected, trigger) {
    if (dialog.open) return;
    media = selected;
    opener = trigger;
    reviewedOnServer = false;
    review = receipts.get(identityKey(media))?.review;
    checking = Boolean(review);
    setStatus("");
    render();
    dialog.showModal();
    cancel.focus();
    if (checking) void checkStatus();
    else void preview();
  }
  dialog.addEventListener("cancel", event => { if (busy) event.preventDefault(); });
  dismissOnBackdrop(dialog, () => { if (!busy) dialog.close(); });
  dialog.addEventListener("close", () => {
    const target = opener?.isConnected ? opener : document.getElementById("review-library-deletion") || document.getElementById("media-detail-title");
    target?.focus({preventScroll: true});
  });

  return {
    wasRemoved(media) {
      return media.library.state === "not_added" && removedFromManager(receipts.get(identityKey(media))?.review.state);
    },
    action(media, canAdminister, isFresh) {
      if (!canAdminister || !media) return null;
      const key = identityKey(media);
      let prior = receipts.get(key);
      if (prior && isFresh) {
        if (media.library.state === "not_added") prior.observedAbsent = true;
        else if (prior.observedAbsent || prior.upstreamId !== media.library.upstream_id) {
          // The manager has a new copy. Its deletion needs its own review.
          receipts.delete(key);
          prior = null;
        }
      }
      if (!prior && (!isFresh || media.library.state !== "managed")) return null;
      const section = element("section", "", "library-deletion-section");
      if (prior?.review.state === "complete") {
        section.append(element("p", "Removed from library and Plex."));
        return section;
      }
      const trigger = textButton(prior ? "Check deletion status" : "Delete from library", prior ? "media-link" : "danger", () => open(media, trigger));
      trigger.id = "review-library-deletion";
      section.append(trigger);
      return section;
    },
  };
}
