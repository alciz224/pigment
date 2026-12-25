<script lang="ts">
  // « Ma caisse » (B9, D-067) : ses reçus du jour, ce que la caisse doit contenir, l'annulation
  // motivée (D66 : un reçu n'est jamais modifié ni effacé), l'arrêté du soir (D69). Le moteur
  // rédige tout : l'écran ne compte rien.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { MaCaisse, RecuAEcran, RecuDuJour } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Wallet from "@lucide/svelte/icons/wallet";
  import Banknote from "@lucide/svelte/icons/banknote";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Receipt from "@lucide/svelte/icons/receipt";
  import Lock from "@lucide/svelte/icons/lock";
  import Ban from "@lucide/svelte/icons/ban";
  import Eye from "@lucide/svelte/icons/eye";
  import Printer from "@lucide/svelte/icons/printer";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Calculator from "@lucide/svelte/icons/calculator";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let c = $state<MaCaisse | null>(null);
  let recu = $state<RecuAEcran | null>(null);
  let recuOuvert = $state("");
  // L'annulation en cours : le reçu et son motif.
  let aAnnuler = $state<RecuDuJour | null>(null);
  let motif = $state("");
  let comptees = $state("");
  let commentaire = $state("");
  let refus = $state("");
  let refusArrete = $state("");
  let envoi = $state(false);

  function remplir(n: MaCaisse | null) {
    c = n;
    if (n?.arrete?.especes_comptees != null) comptees = String(n.arrete.especes_comptees);
    if (n?.arrete?.commentaire) commentaire = n.arrete.commentaire;
  }
  onMount(async () => remplir(await lire<MaCaisse>("/bureau/ma_caisse")));

  async function appeler(chemin: string, corps: object, erreur: (m: string) => void) {
    envoi = true;
    try {
      remplir(await moteur.appeler<MaCaisse>(chemin, corps));
      return true;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else erreur(phrase(err));
      return false;
    } finally {
      envoi = false;
    }
  }

  async function annuler(e: SubmitEvent) {
    e.preventDefault();
    if (!aAnnuler) return;
    refus = "";
    const ok = await appeler(
      "/bureau/ma_caisse/annuler",
      { paiement: aAnnuler.paiement, version: aAnnuler.version, motif },
      (m) => (refus = m),
    );
    if (ok) {
      aAnnuler = null;
      motif = "";
    }
  }

  async function arreter(e: SubmitEvent) {
    e.preventDefault();
    refusArrete = "";
    await appeler(
      "/bureau/ma_caisse/arreter",
      { especes_comptees: Number(comptees), commentaire: commentaire.trim() || null },
      (m) => (refusArrete = m),
    );
  }

  async function voir(r: RecuDuJour, imprimer = false) {
    recuOuvert = r.paiement;
    recu = await lire<RecuAEcran>("/bureau/caisse/recu", { paiement: r.paiement, imprimer });
  }
</script>

{#if recu}
  <header class="bandeau">
    <div>
      <h1>{recu.numero}</h1>
      <p><Receipt size={17} /><span>{recu.date} · {recu.montant}</span></p>
    </div>
    <button class="retour" onclick={() => (recu = null)}><ArrowLeft size={17} /><span>Ma caisse</span></button>
  </header>
  <article class="recu" aria-label="Reçu">
    <header class="recu-tete">
      <div>
        <strong>{recu.ecole}</strong>
        <span>{recu.numero} · {recu.date}</span>
      </div>
      {#if recu.duplicata}<span class="duplicata">DUPLICATA</span>{/if}
    </header>
    {#if recu.annule}<p class="refus">{recu.annule}</p>{/if}
    <ul class="recu-lignes">
      {#each recu.lignes as l, i (i)}
        <li><span><strong>{l.eleve}</strong><small>{l.libelle}</small></span><span>{l.montant}</span></li>
      {/each}
    </ul>
    <p class="recu-total"><span>Total</span><strong>{recu.montant}</strong></p>
    <p class="doux recu-lettres">{recu.en_lettres}</p>
    <dl class="recu-infos">
      <dt>Mode</dt><dd>{recu.mode}</dd>
      <dt>Payé par</dt><dd>{recu.payeur}</dd>
      <dt>Encaissé par</dt><dd>{recu.encaisse_par}</dd>
    </dl>
  </article>
  <div class="actions-recu">
    <button class="secondaire" onclick={async () => (recu = await lire<RecuAEcran>("/bureau/caisse/recu", { paiement: recuOuvert, imprimer: true }))}>
      <Printer size={18} /><span>Imprimer</span>
    </button>
  </div>
{:else if c}
  <header class="bandeau">
    <div>
      <h1>{c.titre}</h1>
      <p><Wallet size={17} /><span>{c.resume}</span></p>
    </div>
  </header>
  {#if c.bloque}
    <div class="vide"><TriangleAlert size={34} /><p>{c.bloque}</p></div>
  {:else}
    <ul class="cartes-caisse" aria-label="La caisse">
      {#each c.cartes as k, i (k.titre)}
        <li class={["carte-caisse", k.ton]}>
          <span class="carte-caisse-tete">
            {#if i === 0}<Banknote size={17} />{:else if i === 1}<Smartphone size={17} />{:else if i === 2}<Receipt size={17} />{:else}<Lock size={17} />{/if}
            {k.titre}
          </span>
          <span class="carte-caisse-valeur">{k.valeur}</span>
          <span class="carte-caisse-detail">{k.detail}</span>
        </li>
      {/each}
    </ul>

    <div class="caisse-jour">
      <section class="formulaire" aria-label="Reçus du jour">
        <header class="entete">
          <span class="pastille-icone"><Receipt size={24} /></span>
          <div>
            <h1>Les reçus du jour</h1>
            <p>Un reçu ne se modifie jamais : une erreur s'annule, avec son motif.</p>
          </div>
        </header>
        <div class="corps">
          {#if c.vide}
            <p class="vide-liste">{c.vide}</p>
          {:else}
            {#each c.recus as r (r.paiement)}
              <div class={["recu-jour", r.annule && "annule"]}>
                <span class="recu-jour-quand">{r.quand}</span>
                <span class="ev-texte">
                  <span class="ev-titre">{r.eleves || r.payeur}</span>
                  <span class="doux">{r.numero} · {r.mode} · payé par {r.payeur}</span>
                  {#if r.annule}<span class="recu-jour-annule">{r.annule}</span>{/if}
                </span>
                <span class="recu-jour-montant">{r.montant}</span>
                <span class="recu-jour-actions">
                  <button class="lien" aria-label={`Voir le reçu ${r.numero}`} onclick={() => voir(r)}><Eye size={18} /></button>
                  {#if r.peut_annuler}
                    <button class="lien danger" aria-label={`Annuler le reçu ${r.numero}`} onclick={() => { aAnnuler = r; motif = ""; refus = ""; }}><Ban size={18} /></button>
                  {/if}
                </span>
              </div>
              {#if aAnnuler?.paiement === r.paiement}
                <form class="annulation" onsubmit={annuler} aria-label="Annulation">
                  <label class="champ">
                    <span class="etiquette">Pourquoi l'annuler ?</span>
                    <span class="saisie"><MessageSquare size={18} /><input id="motif" bind:value={motif} placeholder="Erreur de montant" autocomplete="off" /></span>
                  </label>
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="annulation-actions">
                    <button type="button" class="secondaire" onclick={() => (aAnnuler = null)}>Garder le reçu</button>
                    <button class="principal danger" disabled={envoi}><Ban size={18} /> Annuler le reçu</button>
                  </div>
                </form>
              {/if}
            {/each}
          {/if}
        </div>
      </section>

      {#if c.arrete}
        <form class="formulaire collante" onsubmit={arreter} aria-label="Arrêté de caisse">
          <header class="entete">
            <span class="pastille-icone"><Lock size={24} /></span>
            <div>
              <h1>L'arrêté du soir</h1>
              <p>{c.arrete.consigne}</p>
            </div>
          </header>
          <div class="corps">
            {#if c.arrete.message}
              <p class={["message-arrete", c.arrete.ton]}>
                {#if c.arrete.ton === "bon"}<CircleCheck size={18} />{:else}<TriangleAlert size={18} />{/if}
                {c.arrete.message}
              </p>
            {/if}
            {#if c.arrete.modifiable}
              <label class="champ">
                <span class="etiquette">Espèces comptées</span>
                <span class="saisie"><Calculator size={18} /><input id="comptees" type="number" min="0" step="500" bind:value={comptees} placeholder="0" /><span class="unite">GNF</span></span>
              </label>
              <label class="champ">
                <span class="etiquette">Commentaire <span class="facultatif">s'il y a un écart</span></span>
                <span class="saisie"><MessageSquare size={18} /><input id="commentaire" bind:value={commentaire} placeholder="Billet abîmé rendu au parent" autocomplete="off" /></span>
              </label>
              {#if refusArrete}<Refus message={refusArrete} />{/if}
              <button class="principal" disabled={comptees === "" || envoi}>
                <Lock size={18} /> {c.arrete.etat === "a_faire" ? "Arrêter ma caisse" : "Refaire l'arrêté"}
              </button>
            {/if}
          </div>
        </form>
      {/if}
    </div>
  {/if}
{/if}
