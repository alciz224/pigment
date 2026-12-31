<script lang="ts">
  // Une ligne d'une page : une note, un cours, une absence, un reçu. Tout est écrit par le moteur.
  import type { LignePage } from "../lib/types";
  let { ligne }: { ligne: LignePage } = $props();
</script>

{#if ligne.heures}
  <span class="heures"><strong>{ligne.heures[0]}</strong><small>{ligne.heures[1]}</small></span>
{/if}
<span class="ligne-texte">
  <strong class={{ barree: ligne.barree }}>{ligne.titre}</strong>
  {#if ligne.detail}<small>{ligne.detail}</small>{/if}
  {#if ligne.mot}<span class="mot">{ligne.mot}</span>{/if}
</span>
{#if ligne.valeur || ligne.etat}
  <span class="ligne-bout">
    {#if ligne.valeur}<span class={["valeur", ligne.ton, { barree: ligne.barree }]}>{ligne.valeur}{#if ligne.sous_valeur}<small>{ligne.sous_valeur}</small>{/if}</span>{/if}
    {#if ligne.etat}<span class={["pastille", ligne.ton]}>{ligne.etat}</span>{/if}
  </span>
{/if}
