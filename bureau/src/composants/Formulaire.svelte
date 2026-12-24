<script lang="ts">
  // Un formulaire de la charte (skill design-ecran § 4) : carte blanche, en-tête en dégradé
  // bleu avec son icône, son titre et une phrase d'aide.
  import type { Component, Snippet } from "svelte";

  let {
    icone: Icone,
    titre,
    aide,
    onsubmit,
    children,
  }: {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    icone: Component<any>;
    titre: string;
    aide: string;
    onsubmit: (e: SubmitEvent) => void;
    children: Snippet;
  } = $props();
</script>

<main class="accueil">
  <div class="marque">
    <span class="logo">P</span>
    <span>Pigment<small>Gestion scolaire</small></span>
  </div>
  <form class="formulaire" {onsubmit}>
    <header class="entete">
      <span class="pastille-icone"><Icone size={24} /></span>
      <div>
        <h1>{titre}</h1>
        <p>{aide}</p>
      </div>
    </header>
    <div class="corps">
      {@render children()}
    </div>
  </form>
</main>
