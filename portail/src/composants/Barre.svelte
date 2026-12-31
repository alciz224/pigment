<script lang="ts">
  // La barre du haut, une fois entré : où l'on est, qui est connecté, sortir.
  import LogOut from "@lucide/svelte/icons/log-out";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import { fermer } from "../lib/session.svelte";
  import { remplacer, retour } from "../lib/ecrans.svelte";
  let { personne = "", revenir = false }: { personne?: string; revenir?: boolean } = $props();
  function sortir() {
    void fermer();
    remplacer("connexion");
  }
</script>

<header class="barre">
  {#if revenir}
    <button type="button" class="barre-bouton" onclick={retour}><ArrowLeft size={20} /> Retour</button>
  {:else}
    <img src="/icones/portail-192.png" alt="" width="32" height="32" />
    <span class="barre-nom">{personne}</span>
  {/if}
  <button type="button" class="barre-bouton sortir" onclick={sortir}><LogOut size={20} /> Sortir</button>
</header>
