<script lang="ts">
  // Un fait sur un élève : son icône, sa phrase, déjà écrits par le moteur. Il ouvre sa page. Un
  // fait du courrier dit lui-même ce qu'il ouvre.
  import type { Fait, Porte } from "../lib/types";
  import { aller } from "../lib/ecrans.svelte";
  import Icone from "./Icone.svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let { fait, inscription = "" }: { fait: Fait & { ouvre?: Porte }; inscription?: string } = $props();
</script>

<li>
  <button type="button" class="fait {fait.ton}" onclick={() => aller(fait.ouvre ?? { ecran: "page", inscription, page: fait.genre })}>
    <span class="fait-icone"><Icone genre={fait.genre} /></span>
    <span class="fait-texte">
      <small>{fait.titre}</small>
      <strong>{fait.texte}</strong>
      {#if fait.detail}<span>{fait.detail}</span>{/if}
    </span>
    <ChevronRight size={20} />
  </button>
</li>
