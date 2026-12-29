<script lang="ts">
  // Une part remplie et sa phrase (D-104) : le moteur donne les deux, l'écran dessine.
  import type { Jauge } from "../lib/types";

  let { jauge }: { jauge: Jauge } = $props();
</script>

<span class={["jauge", jauge.ton]}>
  <span class="jauge-trait" aria-hidden="true"><span style:width={`${jauge.part}%`}></span></span>
  <span class="jauge-texte">{jauge.libelle}</span>
</span>
