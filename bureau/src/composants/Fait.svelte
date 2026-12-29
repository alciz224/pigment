<script lang="ts">
  // « C'est fait » (D-104) : en tête de l'écran, et toujours visible quand on a descendu la
  // liste pour agir. Se ferme ; le geste suivant le remplace.
  import type { Snippet } from "svelte";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import X from "@lucide/svelte/icons/x";

  // `de` : la réponse du moteur qui porte ce texte. Deux gestes de suite peuvent dire la même
  // phrase ; la seconde doit se revoir.
  let { texte, de, children }: { texte: string; de: unknown; children?: Snippet } = $props();
  let ferme = $state.raw<unknown>(null);
</script>

{#if ferme !== de}
  <div class="bandeau-fait" role="status">
    <CircleCheck size={18} />
    <span>{texte}</span>
    {#if children}{@render children()}{/if}
    <button type="button" aria-label="Fermer ce message" onclick={() => (ferme = de)}><X size={17} /></button>
  </div>
{/if}
