import { dismissOnBackdrop, setButtonBusy } from "./app-kit.js";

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
function checkedRecord(value, media) {
  if (!value?.identity || identityKey(value.identity) !== identityKey(media) || !idPattern.test(value.id)
    || !states.includes(value.state) || typeof value.title !== "string" || typeof value.folder_name !== "string"
    || typeof value.folder_present !== "boolean") {
    throw new Error("Unrecognized deletion receipt");
  }
  return value;
}

export function createLibraryDeletion({ api, onLibraryChanged }) {
  const receipts = new Map();
  const dialog = element("dialog", "", "media-dialog library-deletion-dialog");
  const title = element("h2", "Delete from library");
  title.id = "library-deletion-heading";
  const detail = element("p");
  const folder = element("p", "", "library-deletion-folder");
  const explanation = element("p", "", "library-deletion-explanation");
  const status = element("p", "", "library-deletion-status");
  status.setAttribute("role", "status");
  const actions = element("div", "", "library-deletion-actions");
  const cancel = textButton("Cancel", "media-dialog-close", () => dialog.close());
  cancel.autofocus = true;
  const confirm = textButton("Delete from library", "library-delete-button", apply);
  actions.append(cancel, confirm);
  dialog.append(title, detail, folder, explanation, status, actions);
  dialog.setAttribute("aria-labelledby", title.id);
  document.body.append(dialog);

  let media = null;
  let review = null;
  let busy = false;
  let checkOnly = false;
  let opener = null;

  function setBusy(value) {
    busy = value;
    cancel.disabled = value;
    setButtonBusy(confirm, value, !review || ["complete", "rejected"].includes(review.state));
  }
  function render() {
    detail.textContent = review ? [review.title, review.year || null].filter(Boolean).join(" · ") : media.title;
    folder.textContent = review?.folder_present ? `Folder: ${review.folder_name}` : "";
    status.textContent = "";
    confirm.hidden = !review || ["complete", "rejected"].includes(review.state);
    cancel.textContent = review?.state === "reviewed" ? "Cancel" : "Close";
    const series = media.kind === "series";
    switch (review?.state) {
      case "reviewed":
        explanation.textContent = review.folder_present
          ? `Delete ${series ? "all seasons, episodes" : "the movie"}, subtitles, and the title’s folder. Downloads will block future automatic requests for this title.`
          : "Remove this title and block automatic reacquisition. This title has no library folder yet.";
        confirm.textContent = checkOnly ? "Check deletion status" : "Delete from library";
        break;
      case "checking_native":
        explanation.textContent = "Deletion was started. The media manager, folder removal, and import exclusion are still being checked.";
        confirm.textContent = "Check deletion status";
        break;
      case "checking_storage":
        explanation.textContent = `${series ? "Sonarr" : "Radarr"} removed the title. Its library folder is still present. Check the manager’s storage access and file deletion log, then check again.`;
        confirm.textContent = "Check folder status";
        break;
      case "checking_exclusion":
        explanation.textContent = "The title and folder are gone. Verify the title in the media manager’s import-list exclusions, then check again.";
        confirm.textContent = "Check import exclusion";
        break;
      case "checking_plex":
        explanation.textContent = "The title and folder are gone, and automatic reacquisition is blocked. Plex removal is still being checked.";
        confirm.textContent = "Check Plex status";
        break;
      case "complete":
        explanation.textContent = "The title was removed from the library and Plex. Automatic reacquisition is blocked.";
        break;
      case "rejected":
        explanation.textContent = `${series ? "Sonarr" : "Radarr"} could not accept the deletion. Review the title again when the manager is available.`;
        break;
      default:
        explanation.textContent = "Checking the title and its library folder…";
    }
    confirm.classList.toggle("library-delete-button", review?.state === "reviewed" && !checkOnly);
    confirm.classList.toggle("media-dialog-close", review?.state !== "reviewed" || checkOnly);
    setBusy(false);
  }
  async function open(selected, trigger) {
    media = selected;
    opener = trigger;
    review = receipts.get(identityKey(media)) || null;
    checkOnly = review !== null;
    render();
    dialog.showModal();
    cancel.focus();
    if (review) return;
    setBusy(true);
    try {
      review = checkedRecord(await api("library-deletions/preview", { method: "POST", body: selectedIdentity(media) }), media);
      render();
    } catch (error) {
      explanation.textContent = "";
      status.textContent = messages[error.code] || "The title could not be reviewed for deletion.";
      setBusy(false);
    }
    cancel.focus();
  }
  async function apply() {
    if (!review || busy) return;
    checkOnly = true;
    receipts.set(identityKey(media), review);
    setBusy(true);
    status.textContent = "Checking deletion…";
    try {
      review = checkedRecord(await api(`library-deletions/confirm/${review.id}`, { method: "POST" }), media);
      if (review.state === "rejected") receipts.delete(identityKey(media));
      else receipts.set(identityKey(media), review);
      if (review.state === "checking_plex" || review.state === "complete") onLibraryChanged(media);
      render();
    } catch (error) {
      const changed = error.code === "library_review_changed" || error.code === "library_download_active";
      if (changed) receipts.delete(identityKey(media));
      render();
      confirm.hidden = changed;
      status.textContent = messages[error.code] || "The result could not be verified. Check this deletion again.";
    }
    cancel.focus();
  }
  dialog.addEventListener("cancel", (event) => { if (busy) event.preventDefault(); });
  dismissOnBackdrop(dialog, () => { if (!busy) dialog.close(); });
  dialog.addEventListener("close", () => {
    if (opener?.isConnected) opener.focus();
    else document.getElementById("media-detail-title")?.focus({ preventScroll: true });
  });

  return {
    action(media, canAdminister, isFresh) {
      if (!canAdminister || !media) return null;
      const receipt = receipts.get(identityKey(media));
      if (!receipt && (!isFresh || media.library.state !== "managed")) return null;
      const section = element("section", "", "library-deletion-section");
      if (receipt?.state === "complete") {
        section.append(element("p", "Removed from library and Plex."));
        return section;
      }
      const trigger = textButton(receipt ? "Check library deletion" : "Delete from library", "media-link library-delete-link", () => void open(media, trigger));
      trigger.id = "review-library-deletion";
      section.append(trigger);
      return section;
    },
  };
}
