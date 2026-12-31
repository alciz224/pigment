<script lang="ts">
  // Quatre temps : créer l'école (une fois, sur l'ordinateur du serveur), relier le poste (une
  // fois), se connecter, travailler.
  import { onMount } from "svelte";
  import { moteur, phrase } from "./lib/moteur";
  import type { Installation } from "./lib/types";
  import Creer from "./ecrans/Creer.svelte";
  import Poste from "./ecrans/Poste.svelte";
  import Connexion from "./ecrans/Connexion.svelte";
  import Cadre from "./ecrans/Cadre.svelte";

  type Etape = "chargement" | "creer" | "poste" | "connexion" | "travail";
  let etape: Etape = $state("chargement");
  let message = $state("");
  let relie = $state(false);
  let installation = $state<Installation | null>(null);

  onMount(() => {
    commencer();
    // Au démarrage de l'ordinateur, le serveur peut arriver après l'application : on le guette
    // tant que rien n'est relié et que personne n'écrit.
    const guet = setInterval(async () => {
      if (etape !== "poste" || relie || installation) return;
      const i = await moteur.installation().catch(() => null);
      const vierge = [...document.querySelectorAll("input")].every((c) => !c.value);
      if (i && etape === "poste" && !relie && vierge) {
        installation = i;
        etape = i.etat === "a_creer" ? "creer" : "connexion";
      }
    }, 4000);
    return () => clearInterval(guet);
  });

  async function commencer() {
    try {
      relie = (await moteur.poste()) !== null;
    } catch (e) {
      message = phrase(e);
    }
    installation = await moteur.installation().catch(() => null);
    if (installation?.etat === "a_creer") etape = "creer";
    else etape = relie || installation ? "connexion" : "poste";
  }

  function sessionFinie() {
    message = "Votre session a pris fin. Reconnectez-vous.";
    etape = "connexion";
  }

  /** Après un changement (école créée, poste relié, première entrée), on relit où l'on en est. */
  async function seConnecter(dit = "") {
    message = dit;
    relie = (await moteur.poste().catch(() => null)) !== null;
    installation = await moteur.installation().catch(() => null);
    etape = "connexion";
  }

  function entrer() {
    message = "";
    relie = true;
    installation = null;
    etape = "travail";
  }
</script>

{#if etape === "creer" && installation}
  <Creer {installation} entre={entrer} connexion={seConnecter} relier={() => (etape = "poste")} />
{:else if etape === "poste"}
  <Poste fait={() => seConnecter()} retour={relie || installation ? commencer : null} />
{:else if etape === "connexion"}
  <Connexion {message} {relie} {installation} connecte={entrer} relier={() => (etape = "poste")} />
{:else if etape === "travail"}
  <Cadre {sessionFinie} deconnecte={() => (etape = "connexion")} />
{/if}
