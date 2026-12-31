<script lang="ts">
  // Un écran que le serveur de l'école connaît et pas cette application : elle est restée sur une
  // version plus ancienne. Son titre, son but, et quoi faire.
  import type { EcranVisible } from "../lib/types";
  import Download from "@lucide/svelte/icons/download";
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
  <Download size={40} />
  <p>Cet écran demande une version plus récente de l'application. La mettre à jour sur ce poste.</p>
  <button class="secondaire" onclick={retour}><ArrowLeft size={17} /><span>Revenir à Aujourd'hui</span></button>
</div>
