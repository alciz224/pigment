<script lang="ts">
  // Un écran du catalogue pas encore construit : son titre et son but, rien d'autre.
  import type { EcranVisible } from "../lib/types";

  let { ecran, retour }: { ecran: EcranVisible; retour: () => void } = $props();
</script>

<header class="titre">
  <h1>{ecran.titre}</h1>
  <p class="sous-titre">{ecran.but}</p>
</header>
<p class="calme">Cet écran arrive bientôt dans l'application.</p>
<button class="lien" onclick={retour}>Revenir à Aujourd'hui</button>
