<script lang="ts">
  // Le cadre des écrans d'avant la connexion : le logo, un titre, une phrase, un formulaire.
  import type { Snippet } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import { retour } from "../lib/ecrans.svelte";

  let {
    titre,
    aide = "",
    seul = false,
    refus = $bindable(""),
    onsubmit,
    children,
    pied,
  }: {
    titre: string;
    aide?: string;
    /** Le premier écran n'a pas de retour. */
    seul?: boolean;
    /** Le refus affiché : il s'efface dès qu'on corrige, sinon il parle d'une saisie qui n'est plus là. */
    refus?: string;
    onsubmit: (e: SubmitEvent) => void;
    children: Snippet;
    pied?: Snippet;
  } = $props();
  let entete: HTMLElement;
  $effect(() => {
    void titre;
    if (!seul) entete.focus({ preventScroll: true });
  });
</script>

<main class="entree">
  <div class="feuille">
    {#if seul}
      <p class="marque"><img src="/icones/portail-192.png" alt="" width="44" height="44" /><span>Portail des familles</span></p>
    {:else}
      <button type="button" class="retour" onclick={retour}><ArrowLeft size={20} /> Retour</button>
    {/if}
    <h1 bind:this={entete} tabindex="-1">{titre}</h1>
    {#if aide}<p class="sous-titre">{aide}</p>{/if}
    <form {onsubmit} oninput={() => (refus = "")} novalidate>{@render children()}</form>
    {#if pied}<div class="pied">{@render pied()}</div>{/if}
  </div>
</main>
