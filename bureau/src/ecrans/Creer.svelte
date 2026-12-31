<script lang="ts">
  // La première fois, sur l'ordinateur du serveur : créer l'école (D-117). Deux temps courts :
  // l'école, puis la personne qui la dirige. Le moteur donne les choix et dit ce qui ne va pas.
  import { tick, untrack } from "svelte";
  import { codeRefus, moteur, phrase } from "../lib/moteur";
  import type { EcoleCreee, Installation } from "../lib/types";
  import Formulaire from "../composants/Formulaire.svelte";
  import CodeDirecteur from "../composants/CodeDirecteur.svelte";
  import Champ from "../composants/Champ.svelte";
  import Refus from "../composants/Refus.svelte";
  import School from "@lucide/svelte/icons/school";
  import UserRound from "@lucide/svelte/icons/user-round";
  import Phone from "@lucide/svelte/icons/phone";
  import Lock from "@lucide/svelte/icons/lock";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";

  let {
    installation,
    entre,
    connexion,
    relier,
  }: {
    installation: Installation;
    /** L'école est créée et la personne connectée. */
    entre: () => void;
    /** L'école est créée ; quelqu'un se connecte. */
    connexion: (dit?: string) => void;
    relier: () => void;
  } = $props();

  let temps = $state<1 | 2>(1);
  let nom = $state("");
  let statut = $state("");
  // Presque toutes les écoles : l'enseignement général [HYPOTHÈSE], un geste suffit pour changer.
  let enseignement = $state(untrack(() => installation.enseignements[0]?.valeur ?? ""));
  let cycles = $state<string[]>([]);
  let directeur = $state({ prenom: "", nom: "", identifiant: "" });
  let motDePasse = $state("");
  let encore = $state("");
  let absent = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let creee = $state<EcoleCreee | null>(null);

  const complet = $derived(
    directeur.prenom.trim() && directeur.nom.trim() && directeur.identifiant.trim() && (absent || (motDePasse && motDePasse === encore)),
  );

  async function aller(t: 1 | 2) {
    temps = t;
    refus = "";
    await tick();
    document.querySelector<HTMLInputElement>(".formulaire input")?.focus();
  }

  async function creer() {
    refus = "";
    envoi = true;
    try {
      creee = await moteur.creerEcole({
        nom_ecole: nom,
        statut_juridique: statut,
        type_enseignement: enseignement,
        cycles,
        directeur_nom: directeur.nom,
        directeur_prenom: directeur.prenom,
        directeur_identifiant: directeur.identifiant,
        directeur_mot_de_passe: absent ? null : motDePasse,
      });
    } catch (e) {
      // Créée depuis une autre fenêtre, ou réponse perdue en route : il reste à se connecter.
      if (codeRefus(e) === "DEJA_INSTALLE") return connexion(phrase(e));
      refus = phrase(e);
      envoi = false;
      return;
    }
    if (!creee.remise) {
      // L'école existe : si l'entrée échoue, la connexion ordinaire prend le relais.
      await moteur.connecter(directeur.identifiant, motDePasse).then(entre, () => connexion());
    }
    envoi = false;
  }

  function envoyer(e: SubmitEvent) {
    e.preventDefault();
    if (temps === 1) aller(2);
    else creer();
  }
</script>

{#if creee?.remise}
  <CodeDirecteur titre={creee.phrase} remise={creee.remise} fait={() => connexion()} />
{:else}
  <Formulaire
    icone={temps === 1 ? School : UserRound}
    titre={temps === 1 ? "Créer votre école" : "Qui dirige l'école ?"}
    aide={temps === 1 ? "Étape 1 sur 2. Tout se corrige ensuite." : "Étape 2 sur 2. Cette personne a tous les droits."}
    onsubmit={envoyer}
  >
    {#if temps === 1}
      <Champ etiquette="Nom de l'école" icone={School} bind:value={nom} placeholder="Groupe scolaire Kaloum" autocomplete="off" />
      <div class="creer-paire">
        <div class="creer-choix">
          <span class="etiquette" id="creer-statut">École</span>
          <span class="segments" role="group" aria-labelledby="creer-statut">
            {#each installation.statuts as s (s.valeur)}<button type="button" class={[statut === s.valeur && "choisie"]} aria-pressed={statut === s.valeur} onclick={() => (statut = s.valeur)}>{s.libelle}</button>{/each}
          </span>
        </div>
        <div class="creer-choix">
          <span class="etiquette" id="creer-enseignement">Enseignement</span>
          <span class="segments" role="group" aria-labelledby="creer-enseignement">
            {#each installation.enseignements as s (s.valeur)}<button type="button" class={[enseignement === s.valeur && "choisie"]} aria-pressed={enseignement === s.valeur} onclick={() => (enseignement = s.valeur)}>{s.libelle}</button>{/each}
          </span>
        </div>
      </div>
      <fieldset class="creer-cycles">
        <legend class="etiquette">Cycles ouverts</legend>
        {#each installation.cycles as c (c.cycle)}
          <label class={["creer-cycle", cycles.includes(c.cycle) && "choisi"]}>
            <input type="checkbox" value={c.cycle} bind:group={cycles} />
            <span><strong>{c.libelle}</strong><small>{c.detail}</small></span>
          </label>
        {/each}
      </fieldset>
      <button type="submit" class="principal" disabled={!nom.trim() || !statut || !cycles.length}>Continuer <ArrowRight size={18} /></button>
      <button type="button" class="lien" onclick={relier}>L'école existe déjà : relier ce poste</button>
    {:else}
      <div class="deux">
        <Champ etiquette="Prénom" icone={UserRound} bind:value={directeur.prenom} autocomplete="off" />
        <Champ etiquette="Nom" icone={UserRound} bind:value={directeur.nom} autocomplete="off" />
      </div>
      <Champ etiquette="Téléphone" icone={Phone} bind:value={directeur.identifiant} inputmode="tel" placeholder="622 00 00 00" autocomplete="off" aide="Il sert à se connecter." />
      {#if !absent}
        <Champ etiquette="Mot de passe" icone={Lock} type="password" bind:value={motDePasse} autocomplete="new-password" aide="8 caractères au moins." />
        <Champ etiquette="Le même, encore une fois" icone={Lock} type="password" bind:value={encore} autocomplete="new-password" />
        {#if encore && encore !== motDePasse}<p class="doux">Les deux mots de passe ne sont pas encore les mêmes.</p>{/if}
      {/if}
      <label class="case"><input type="checkbox" bind:checked={absent} /> Cette personne n'est pas là : lui remettre un code</label>
      {#if refus}<Refus message={refus} />{/if}
      <button type="submit" class="principal" disabled={envoi || !complet}>{envoi ? "Un instant…" : "Créer l'école"}</button>
      <button type="button" class="lien" disabled={envoi} onclick={() => aller(1)}><ArrowLeft size={16} /> Revenir à l'école</button>
    {/if}
  </Formulaire>
{/if}
