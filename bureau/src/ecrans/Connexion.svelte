<script lang="ts">
  import { moteur, phrase } from "../lib/moteur";
  import Formulaire from "../composants/Formulaire.svelte";
  import Champ from "../composants/Champ.svelte";
  import Refus from "../composants/Refus.svelte";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import Phone from "@lucide/svelte/icons/phone";
  import Lock from "@lucide/svelte/icons/lock";
  import Info from "@lucide/svelte/icons/info";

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

<Formulaire
  icone={GraduationCap}
  titre="Connexion"
  aide="Entrez avec votre numéro de téléphone et votre mot de passe."
  onsubmit={entrer}
>
  {#if message}<p class="info"><Info size={18} /><span>{message}</span></p>{/if}
  <!-- svelte-ignore a11y_autofocus -->
  <Champ
    etiquette="Identifiant (votre numéro de téléphone)"
    icone={Phone}
    bind:value={identifiant}
    autocomplete="username"
    inputmode="tel"
    placeholder="622 00 00 00"
    autofocus
  />
  <Champ
    etiquette="Mot de passe"
    icone={Lock}
    type="password"
    bind:value={motDePasse}
    autocomplete="current-password"
  />
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi || !identifiant || !motDePasse}>
    {envoi ? "Un instant…" : "Entrer"}
  </button>
  <button type="button" class="lien" onclick={relier}>Relier ce poste à une autre école</button>
</Formulaire>
