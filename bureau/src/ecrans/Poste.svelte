<script lang="ts">
  // Une seule fois par poste : où est le serveur de l'école, et la clé du poste.
  import { moteur, phrase } from "../lib/moteur";
  import Formulaire from "../composants/Formulaire.svelte";
  import Champ from "../composants/Champ.svelte";
  import Refus from "../composants/Refus.svelte";
  import School from "@lucide/svelte/icons/school";
  import Server from "@lucide/svelte/icons/server";
  import KeyRound from "@lucide/svelte/icons/key-round";

  let { fait }: { fait: () => void } = $props();
  let adresse = $state("");
  let cle = $state("");
  let refus = $state("");
  let envoi = $state(false);

  async function relier(e: SubmitEvent) {
    e.preventDefault();
    refus = "";
    envoi = true;
    try {
      await moteur.configurerPoste(adresse, cle);
      fait();
    } catch (err) {
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

<Formulaire
  icone={School}
  titre="Relier ce poste à l'école"
  aide="Une seule fois. L'adresse et la clé ont été données quand ce poste a été inscrit."
  onsubmit={relier}
>
  <Champ
    etiquette="Adresse du serveur de l'école"
    icone={Server}
    bind:value={adresse}
    placeholder="192.168.1.10:8080"
    autocomplete="off"
    aide="Le serveur de l'école, sur le réseau de l'école."
  />
  <Champ
    etiquette="Clé du poste"
    icone={KeyRound}
    bind:value={cle}
    autocomplete="off"
    spellcheck="false"
    aide="Elle reste sur ce poste et n'est jamais montrée."
  />
  {#if refus}<Refus message={refus} />{/if}
  <button type="submit" class="principal" disabled={envoi}>
    {envoi ? "Un instant…" : "Relier le poste"}
  </button>
</Formulaire>
