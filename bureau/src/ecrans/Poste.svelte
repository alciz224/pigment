<script lang="ts">
  // Une seule fois par poste : où est le serveur de l'école, et la clé du poste.
  import { moteur, phrase } from "../lib/moteur";

  let { fait }: { fait: () => void } = $props();
  let adresse = $state("");
  let cle = $state("");
  let refus = $state("");
  let envoi = $state(false);

  async function relier(e: SubmitEvent) {
    e.preventDefault();
    refus = "";
    envoi = true;
    try {
      await moteur.configurerPoste(adresse, cle);
      fait();
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<main class="accueil">
  <form class="boite" onsubmit={relier}>
    <h1>Relier ce poste à l'école</h1>
    <p class="aide">
      Une seule fois. L'adresse et la clé ont été données quand ce poste a été inscrit.
    </p>
    <label>
      Adresse du serveur de l'école
      <input bind:value={adresse} placeholder="192.168.1.10:8080" autocomplete="off" />
    </label>
    <label>
      Clé du poste
      <input bind:value={cle} autocomplete="off" spellcheck="false" />
    </label>
    {#if refus}<p class="refus" role="alert">{refus}</p>{/if}
    <button type="submit" disabled={envoi}>Relier le poste</button>
  </form>
</main>
