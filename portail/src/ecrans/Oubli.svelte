<script lang="ts">
  // Mot de passe oublié (D84) : un code vers le téléphone ou l'e-mail vérifié, puis un nouveau
  // mot de passe. La réponse ne dit pas si le compte existe (D79).
  import { cloud, demander, ouvrir, phrase } from "../lib/session.svelte";
  import { aller, remplacer } from "../lib/ecrans.svelte";
  import { installe } from "../lib/appareil.svelte";
  import type { CodeEnvoye, Session } from "../lib/types";
  import Entree from "../composants/Entree.svelte";
  import Champ from "../composants/Champ.svelte";
  import Garder from "../composants/Garder.svelte";
  import Refus from "../composants/Refus.svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Info from "@lucide/svelte/icons/info";
  import User from "@lucide/svelte/icons/user";
  import Lock from "@lucide/svelte/icons/lock";
  import MessageSquare from "@lucide/svelte/icons/message-square";

  let identifiant = $state("");
  let code = $state("");
  let motDePasse = $state("");
  let garder = $state(installe);
  let parti = $state<CodeEnvoye | null>(null);
  let refus = $state("");
  let envoi = $state(false);

  async function faire(geste: () => Promise<void>) {
    if (envoi) return;
    refus = "";
    envoi = true;
    try {
      await geste();
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
  const envoyerUnCode = () =>
    faire(async () => {
      parti = await demander<CodeEnvoye>("/portail/mot-de-passe/code", { identifiant });
      code = "";
    });
  const changer = () =>
    faire(async () => {
      await demander("/portail/mot-de-passe", { demande: parti!.demande, code, mot_de_passe: motDePasse });
      ouvrir(await demander<Session>("/portail/session", { identifiant, mot_de_passe: motDePasse, garder }));
      remplacer("accueil");
    });
  function valider(e: SubmitEvent) {
    e.preventDefault();
    void (parti ? changer() : envoyerUnCode());
  }
</script>

{#if !cloud.codes && !parti}
  <Entree titre="Mot de passe oublié" aide="Passer au secrétariat de l'école : il vous remettra un nouveau code." onsubmit={(e) => { e.preventDefault(); aller("code"); }}>
    <button type="submit" class="principal"><KeyRound size={20} /> J'ai un code</button>
  </Entree>
{:else if !parti}
  <Entree titre="Mot de passe oublié" aide="Un code sera envoyé à votre téléphone ou à votre e-mail." bind:refus onsubmit={valider}>
    <Champ etiquette="Téléphone ou e-mail" icone={User} bind:value={identifiant} autocomplete="username" autocapitalize="none" spellcheck="false" />
    {#if refus}<Refus message={refus} />{/if}
    <button type="submit" class="principal" disabled={envoi || !identifiant.trim()}>{envoi ? "Un instant…" : "Recevoir le code"}</button>
    <p class="info"><Info size={20} /><span>L'école vous avait donné un code sur un papier ? Le secrétariat vous en remettra un nouveau.</span></p>
  </Entree>
{:else}
  <Entree titre="Un nouveau mot de passe" aide={parti.phrase} bind:refus onsubmit={valider}>
    <Champ etiquette="Code" icone={MessageSquare} bind:value={code} inputmode="numeric" autocomplete="one-time-code" />
    <Champ etiquette="Choisir un mot de passe" icone={Lock} type="password" bind:value={motDePasse} autocomplete="new-password" aide="8 caractères au moins. À garder pour vous." />
    <Garder bind:garder />
    {#if refus}<Refus message={refus} />{/if}
    <button type="submit" class="principal" disabled={envoi || !code.trim() || !motDePasse}>{envoi ? "Un instant…" : "Entrer"}</button>
    <button type="button" class="lien centre" disabled={envoi} onclick={envoyerUnCode}>Rien reçu : envoyer un autre code</button>
  </Entree>
{/if}
