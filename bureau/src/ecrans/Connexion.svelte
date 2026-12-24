<script lang="ts">
  import { moteur, phrase } from "../lib/moteur";

  let {
    message = "",
    connecte,
    relier,
  }: { message?: string; connecte: () => void; relier: () => void } = $props();

  let identifiant = $state("");
  let motDePasse = $state("");
  let refus = $state("");
  let envoi = $state(false);

  async function entrer(e: SubmitEvent) {
    e.preventDefault();
    refus = "";
    envoi = true;
    try {
      await moteur.connecter(identifiant, motDePasse);
      motDePasse = "";
      connecte();
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<main class="accueil">
  <form class="boite" onsubmit={entrer}>
    <h1>Connexion</h1>
    {#if message}<p class="info">{message}</p>{/if}
    <label>
      Identifiant (votre numéro de téléphone)
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={identifiant} autocomplete="username" inputmode="tel" autofocus />
    </label>
    <label>
      Mot de passe
      <input type="password" bind:value={motDePasse} autocomplete="current-password" />
    </label>
    {#if refus}<p class="refus" role="alert">{refus}</p>{/if}
    <button type="submit" disabled={envoi || !identifiant || !motDePasse}>Entrer</button>
    <button type="button" class="lien" onclick={relier}>Relier ce poste à une autre école</button>
  </form>
</main>
