<script lang="ts">
  import { cloud, demander, ouvrir, phrase, regarder, session } from "../lib/session.svelte";
  import { aller, remplacer } from "../lib/ecrans.svelte";
  import { onMount } from "svelte";
  import { installe } from "../lib/appareil.svelte";
  import type { Session } from "../lib/types";
  import Entree from "../composants/Entree.svelte";
  import Champ from "../composants/Champ.svelte";
  import Garder from "../composants/Garder.svelte";
  import Refus from "../composants/Refus.svelte";
  import User from "@lucide/svelte/icons/user";
  import Lock from "@lucide/svelte/icons/lock";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Info from "@lucide/svelte/icons/info";

  let identifiant = $state("");
  let motDePasse = $state("");
  let garder = $state(installe);
  let refus = $state("");
  let envoi = $state(false);

  onMount(regarder);

  async function entrer(e: SubmitEvent) {
    e.preventDefault();
    if (envoi) return;
    refus = "";
    envoi = true;
    try {
      ouvrir(await demander<Session>("/portail/session", { identifiant, mot_de_passe: motDePasse, garder }));
      remplacer("accueil");
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<Entree seul titre="Suivre la scolarité" aide="Les cours, les notes, les absences et les frais de l'école." bind:refus onsubmit={entrer}>
  {#if session.message && !refus}<p class="info" role="status"><Info size={20} /><span>{session.message}</span></p>{/if}
  <Champ etiquette="Téléphone, e-mail ou nom de connexion" icone={User} bind:value={identifiant} autocomplete="username" autocapitalize="none" spellcheck="false" />
  <Champ etiquette="Mot de passe" icone={Lock} type="password" bind:value={motDePasse} autocomplete="current-password" />
  <Garder bind:garder />
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi || !identifiant.trim() || !motDePasse}>{envoi ? "Un instant…" : "Entrer"}</button>
  <button type="button" class="lien centre" onclick={() => aller("oubli")}>Mot de passe oublié</button>
  {#snippet pied()}
    <h2>Première visite</h2>
    <button type="button" class="secondaire" onclick={() => aller("code")}><KeyRound size={20} /><span>J'ai un code<small>Donné par l'école, sur un papier</small></span></button>
    {#if cloud.codes}
      <button type="button" class="secondaire" onclick={() => aller("compte")}><UserPlus size={20} /><span>Créer mon compte<small>Avec mon téléphone ou mon e-mail</small></span></button>
    {:else}
      <p class="sous-titre">Pas encore de code ? Le demander au secrétariat de l'école.</p>
    {/if}
  {/snippet}
</Entree>
