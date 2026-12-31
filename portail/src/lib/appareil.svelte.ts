// Ce que le portail sait de l'appareil : ouvert depuis l'écran d'accueil ou non.
interface Invitation extends Event {
  prompt(): Promise<void>;
}

export const installe =
  matchMedia("(display-mode: standalone)").matches ||
  (navigator as Navigator & { standalone?: boolean }).standalone === true;

const iphone = /iPhone|iPad|iPod/.test(navigator.userAgent);

/** `bouton` : le navigateur sait poser l'icône ; `iphone` : la personne le fait elle-même. */
export const ajout = $state<{ comment: "bouton" | "iphone" | "" }>({
  comment: !installe && iphone ? "iphone" : "",
});

let invitation: Invitation | null = null;
addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault();
  invitation = e as Invitation;
  if (!installe) ajout.comment = "bouton";
});
addEventListener("appinstalled", () => (ajout.comment = ""));

export async function poserSurLEcran() {
  await invitation?.prompt();
  invitation = null;
  ajout.comment = "";
}
