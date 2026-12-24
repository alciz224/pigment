<script lang="ts">
  // Un écran du catalogue pas encore construit : son titre et son but, rien d'autre.
  import type { EcranVisible } from "../lib/types";
  import Construction from "@lucide/svelte/icons/construction";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";

  let { ecran, retour }: { ecran: EcranVisible; retour: () => void } = $props();
</script>

<header class="bandeau">
  <div>
    <h1>{ecran.titre}</h1>
    <p><span>{ecran.but}</span></p>
  </div>
</header>
<div class="vide">
  <Construction size={40} />
  <p>Cet écran arrive bientôt dans l'application.</p>
  <button class="secondaire" onclick={retour}><ArrowLeft size={17} /><span>Revenir à Aujourd'hui</span></button>
</div>
