<script lang="ts">
  // Un fait sur un élève : son icône, sa phrase, déjà écrits par le moteur. Il ouvre sa page.
  import type { Fait } from "../lib/types";
  import { icone } from "../lib/icones";
  import { aller } from "../lib/ecrans.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { fait, inscription }: { fait: Fait; inscription: string } = $props();
  const Icone = $derived(icone(fait.genre));
</script>

<li>
  <button type="button" class="fait {fait.ton}" onclick={() => aller({ ecran: "page", inscription, page: fait.genre })}>
    <span class="fait-icone"><Icone size={20} /></span>
    <span class="fait-texte">
      <small>{fait.titre}</small>
      <strong>{fait.texte}</strong>
      {#if fait.detail}<span>{fait.detail}</span>{/if}
    </span>
    <ChevronRight size={20} />
  </button>
</li>
