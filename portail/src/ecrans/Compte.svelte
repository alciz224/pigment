<script lang="ts">
  // Créer son compte (D77, D84) : qui l'on est, puis le code reçu sur son téléphone.
  import { demander, ouvrir, phrase } from "../lib/session.svelte";
  import { remplacer } from "../lib/ecrans.svelte";
  import { installe } from "../lib/appareil.svelte";
  import type { CodeEnvoye, Session } from "../lib/types";
  import Entree from "../composants/Entree.svelte";
  import Champ from "../composants/Champ.svelte";
  import Garder from "../composants/Garder.svelte";
  import Refus from "../composants/Refus.svelte";
  import User from "@lucide/svelte/icons/user";
  import Phone from "@lucide/svelte/icons/phone";
  import Lock from "@lucide/svelte/icons/lock";
  import MessageSquare from "@lucide/svelte/icons/message-square";

  let prenom = $state("");
  let nom = $state("");
  let identifiant = $state("");
  let motDePasse = $state("");
  let garder = $state(installe);
  let code = $state("");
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
      parti = await demander<CodeEnvoye>("/portail/compte", { nom, prenom, identifiant, mot_de_passe: motDePasse });
      code = "";
    });
  const confirmer = () =>
    faire(async () => {
      ouvrir(
        await demander<Session>("/portail/compte/confirmation", { demande: parti!.demande, code, identifiant, mot_de_passe: motDePasse, garder }),
      );
      remplacer("accueil");
    });
  function valider(e: SubmitEvent) {
    e.preventDefault();
    void (parti ? confirmer() : envoyerUnCode());
  }
</script>

{#if !parti}
  <Entree titre="Créer mon compte" aide="Un code sera envoyé pour vérifier votre téléphone ou votre e-mail." bind:refus onsubmit={valider}>
    <Champ etiquette="Prénom" icone={User} bind:value={prenom} autocomplete="given-name" autocapitalize="words" />
    <Champ etiquette="Nom" icone={User} bind:value={nom} autocomplete="family-name" autocapitalize="words" />
    <Champ etiquette="Téléphone ou e-mail" icone={Phone} bind:value={identifiant} autocomplete="username" autocapitalize="none" spellcheck="false" placeholder="622 00 00 00" />
    <Champ etiquette="Choisir un mot de passe" icone={Lock} type="password" bind:value={motDePasse} autocomplete="new-password" aide="8 caractères au moins. À garder pour vous." />
    <Garder bind:garder />
    {#if refus}<Refus message={refus} />{/if}
    <button type="submit" class="principal" disabled={envoi || !prenom.trim() || !nom.trim() || !identifiant.trim() || !motDePasse}>{envoi ? "Un instant…" : "Recevoir le code"}</button>
  </Entree>
{:else}
  <Entree titre="Le code reçu" aide={parti.phrase} bind:refus onsubmit={valider}>
    <Champ etiquette="Code" icone={MessageSquare} bind:value={code} inputmode="numeric" autocomplete="one-time-code" />
    {#if refus}<Refus message={refus} />{/if}
    <button type="submit" class="principal" disabled={envoi || !code.trim()}>{envoi ? "Un instant…" : "Entrer"}</button>
    <button type="button" class="lien centre" disabled={envoi} onclick={envoyerUnCode}>Rien reçu : envoyer un autre code</button>
    <button type="button" class="lien centre" disabled={envoi} onclick={() => { parti = null; refus = ""; }}>Corriger mon téléphone ou mon e-mail</button>
  </Entree>
{/if}
