<script lang="ts">
  // « J'ai un code » (D84) : le compte ouvert par l'école, le code remis en main propre.
  import { demander, ouvrir, phrase } from "../lib/session.svelte";
  import { remplacer } from "../lib/ecrans.svelte";
  import { installe } from "../lib/appareil.svelte";
  import type { Session } from "../lib/types";
  import Entree from "../composants/Entree.svelte";
  import Champ from "../composants/Champ.svelte";
  import Garder from "../composants/Garder.svelte";
  import Refus from "../composants/Refus.svelte";
  import User from "@lucide/svelte/icons/user";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Lock from "@lucide/svelte/icons/lock";

  let { nom = "" }: { nom?: string } = $props();
  // svelte-ignore state_referenced_locally
  let identifiant = $state(nom);
  let code = $state("");
  let motDePasse = $state("");
  let garder = $state(installe);
  let refus = $state("");
  let envoi = $state(false);

  async function entrer(e: SubmitEvent) {
    e.preventDefault();
    if (envoi) return;
    refus = "";
    envoi = true;
    try {
      ouvrir(await demander<Session>("/portail/compte/activation", { identifiant, code, mot_de_passe: motDePasse, garder }));
      remplacer("accueil");
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<Entree titre="J'ai un code" aide="Recopier le papier remis par l'école, puis choisir un mot de passe." bind:refus onsubmit={entrer}>
  <Champ etiquette="Nom de connexion" icone={User} bind:value={identifiant} autocomplete="username" autocapitalize="none" spellcheck="false" />
  <Champ etiquette="Code" icone={KeyRound} bind:value={code} autocomplete="one-time-code" autocapitalize="characters" spellcheck="false" />
  <Champ etiquette="Choisir un mot de passe" icone={Lock} type="password" bind:value={motDePasse} autocomplete="new-password" aide="8 caractères au moins. À garder pour vous." />
  <Garder bind:garder />
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi || !identifiant.trim() || !code.trim() || !motDePasse}>{envoi ? "Un instant…" : "Entrer"}</button>
</Entree>
