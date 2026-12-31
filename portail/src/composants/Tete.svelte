<script lang="ts">
  // Le haut d'une page : son icône, son titre, et de qui elle parle.
  import Icone from "./Icone.svelte";
  let { genre, titre, eleve = "", classe = "" }: { genre: string; titre: string; eleve?: string; classe?: string } = $props();
</script>

<header class="page-tete">
  <span class="fait-icone"><Icone {genre} size={22} /></span>
  <div>
    <h1>{titre}</h1>
    {#if eleve}<p class="sous-titre">{eleve}</p>{/if}
    {#if classe}<p class="sous-titre">{classe}</p>{/if}
  </div>
</header>
