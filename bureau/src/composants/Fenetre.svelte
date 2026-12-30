<script lang="ts">
  // Une fenêtre au-dessus de l'écran (D-104), pour créer ou modifier une fiche. L'écran dessous
  // ne bouge pas et ne répond plus. Échap et la croix ferment ; un clic à côté ne ferme rien :
  // ce qui est déjà écrit ne se perd pas.
  import { onMount, type Snippet } from "svelte";
  import X from "@lucide/svelte/icons/x";

  let { fermer, children }: { fermer: () => void; children: Snippet } = $props();
  let fenetre: HTMLDialogElement;

  onMount(() => {
    const avant = document.activeElement;
    fenetre.setAttribute("aria-label", fenetre.querySelector("h1")?.textContent ?? "");
    fenetre.showModal();
    return () => {
      if (avant instanceof HTMLElement && avant.isConnected) avant.focus({ preventScroll: true });
    };
  });
</script>

<dialog
  bind:this={fenetre}
  class="fenetre"
  oncancel={(e) => {
    // Renoncer à choisir un fichier envoie aussi « cancel » : la fenêtre reste.
    if (e.target !== e.currentTarget) return;
    e.preventDefault();
    fermer();
  }}
>
  {@render children()}
  <button type="button" class="fenetre-fermer" aria-label="Fermer" onclick={fermer}><X size={20} /></button>
</dialog>
