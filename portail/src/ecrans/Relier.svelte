<script lang="ts">
  // Mon code à montrer au secrétariat (D84) : un dessin à scanner, et le même à recopier.
  import { phrase } from "../lib/session.svelte";
  import { demanderUnCode, montre } from "../lib/code.svelte";
  import Barre from "../composants/Barre.svelte";
  import Refus from "../composants/Refus.svelte";
  import QrCode from "@lucide/svelte/icons/qr-code";

  let refus = $state("");
  let envoi = $state(false);
  let entete: HTMLElement;
  $effect(() => entete.focus({ preventScroll: true }));

  async function demander() {
    if (envoi) return;
    refus = "";
    envoi = true;
    try {
      await demanderUnCode();
    } catch (e) {
      refus = phrase(e);
    } finally {
      envoi = false;
    }
  }
</script>

<Barre revenir />
<main class="page">
  <h1 bind:this={entete} tabindex="-1">Mon code pour l'école</h1>
  <p class="sous-titre">À montrer au secrétariat de l'école, sur place. L'école vérifie qui vous êtes, puis relie votre enfant.</p>
  {#if refus}<Refus message={refus} />{/if}
  {#if montre.code}
    <section class="eleve code-montre">
      {#if montre.code.dessin}
        <svg viewBox="0 0 {montre.code.dessin.cote} {montre.code.dessin.cote}" role="img" aria-label="Le même code, à scanner" shape-rendering="crispEdges">
          <path d={montre.code.dessin.trace} />
        </svg>
      {/if}
      <p class="code-court">{montre.code.court}</p>
      <p class="sous-titre">{montre.code.phrase}</p>
    </section>
    <button type="button" class="lien centre" disabled={envoi} onclick={demander}>{envoi ? "Un instant…" : "Donner un nouveau code"}</button>
  {:else}
    <button type="button" class="principal" disabled={envoi} onclick={demander}><QrCode size={20} /> {envoi ? "Un instant…" : "Montrer mon code"}</button>
  {/if}
</main>
