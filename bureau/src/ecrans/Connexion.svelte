<script lang="ts">
  import { moteur, phrase } from "../lib/moteur";
  import Formulaire from "../composants/Formulaire.svelte";
  import Champ from "../composants/Champ.svelte";
  import Refus from "../composants/Refus.svelte";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import Phone from "@lucide/svelte/icons/phone";
  import Lock from "@lucide/svelte/icons/lock";
  import KeyRound from "@lucide/svelte/icons/key-round";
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
  // Première connexion : le code remis par l'école, puis un mot de passe à soi (D84).
  let premiere = $state(false);
  let code = $state("");
  let nouveau = $state("");
  let encore = $state("");

  function changer(p: boolean) {
    premiere = p;
    refus = code = nouveau = encore = motDePasse = "";
  }

  async function entrer(e: SubmitEvent) {
    e.preventDefault();
    refus = "";
    envoi = true;
    try {
      if (premiere) {
        await moteur.appeler("/bureau/compte/activer", { identifiant, code, mot_de_passe: nouveau });
        // Le code a servi : si l'entrée échoue, on reprend avec le mot de passe choisi.
        motDePasse = nouveau;
        premiere = false;
        code = nouveau = encore = "";
      }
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
  titre={premiere ? "Première connexion" : "Connexion"}
  aide={premiere
    ? "Entrez le code remis par l'école, puis choisissez votre mot de passe."
    : "Entrez avec votre numéro de téléphone et votre mot de passe."}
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
  {#if premiere}
    <Champ etiquette="Code remis par l'école" icone={KeyRound} bind:value={code} autocomplete="one-time-code" placeholder="AB12 CD34" />
    <Champ etiquette="Nouveau mot de passe" icone={Lock} type="password" bind:value={nouveau} autocomplete="new-password" />
    <Champ etiquette="Le même, encore une fois" icone={Lock} type="password" bind:value={encore} autocomplete="new-password" />
    {#if encore && encore !== nouveau}<p class="doux">Les deux mots de passe ne sont pas encore les mêmes.</p>{/if}
  {:else}
    <Champ
      etiquette="Mot de passe"
      icone={Lock}
      type="password"
      bind:value={motDePasse}
      autocomplete="current-password"
    />
  {/if}
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi || !identifiant || (premiere ? !code || !nouveau || nouveau !== encore : !motDePasse)}>
    {envoi ? "Un instant…" : "Entrer"}
  </button>
  <button type="button" class="lien" onclick={() => changer(!premiere)}>{premiere ? "J'ai déjà un mot de passe" : "J'ai un code : première connexion"}</button>
  <button type="button" class="lien" onclick={relier}>Relier ce poste à une autre école</button>
</Formulaire>
