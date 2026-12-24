<script lang="ts">
  // Trois temps : relier le poste (une fois), se connecter, travailler.
  import { onMount } from "svelte";
  import { moteur, phrase } from "./lib/moteur";
  import Poste from "./ecrans/Poste.svelte";
  import Connexion from "./ecrans/Connexion.svelte";
  import Cadre from "./ecrans/Cadre.svelte";

  type Etape = "chargement" | "poste" | "connexion" | "travail";
  let etape: Etape = $state("chargement");
  let message = $state("");

  onMount(async () => {
    try {
      etape = (await moteur.poste()) ? "connexion" : "poste";
    } catch (e) {
      message = phrase(e);
      etape = "poste";
    }
  });

  function sessionFinie() {
    message = "Votre session a pris fin. Reconnectez-vous.";
    etape = "connexion";
  }
</script>

{#if etape === "poste"}
  <Poste fait={() => (etape = "connexion")} />
{:else if etape === "connexion"}
  <Connexion
    {message}
    connecte={() => {
      message = "";
      etape = "travail";
    }}
    relier={() => (etape = "poste")}
  />
{:else if etape === "travail"}
  <Cadre {sessionFinie} deconnecte={() => (etape = "connexion")} />
{/if}
