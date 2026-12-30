<script lang="ts">
  // « Encaisser » (ECRANS.md § 5.3, B4 D-062) : chercher l'élève, voir ce qu'il doit, taper le
  // montant (le moteur propose la répartition et refuse une avance), choisir le mode, encaisser,
  // puis le reçu. L'écran ne calcule rien : tout le texte vient du moteur.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EleveACaisse, Encaissement, RecuAEcran } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import Wallet from "@lucide/svelte/icons/wallet";
  import Search from "@lucide/svelte/icons/search";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Banknote from "@lucide/svelte/icons/banknote";
  import Receipt from "@lucide/svelte/icons/receipt";
  import Printer from "@lucide/svelte/icons/printer";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import User from "@lucide/svelte/icons/user";
  import Hash from "@lucide/svelte/icons/hash";
  import Info from "@lucide/svelte/icons/info";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import X from "@lucide/svelte/icons/x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";

  let {
    lire,
    sessionFinie,
    pour,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    // Ouvert depuis la fiche d'un élève : son inscription, le compte s'ouvre aussitôt.
    pour?: string;
  } = $props();

  let texte = $state("");
  let trouves = $state<EleveACaisse[] | null>(null);
  let inscriptions = $state<string[]>([]);
  // Les frais cochés : vide (null) tant que la caisse n'a rien décoché, tous les frais comptent.
  let choisis = $state<string[] | null>(null);
  let caisse = $state<Encaissement | null>(null);
  let ajout = $state(false);
  let montant = $state("");
  let mode = $state("");
  let reference = $state("");
  let payeur = $state("");
  let recu = $state<RecuAEcran | null>(null);
  let refus = $state("");
  let envoi = $state(false);
  let paiement = "";
  let recherche = 0;
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  onMount(async () => {
    if (pour) {
      inscriptions = [pour];
      await relire(false);
      await tick();
      document.querySelector<HTMLInputElement>("#montant")?.focus();
    } else document.querySelector<HTMLInputElement>("#chercher")?.focus();
  });

  const modeChoisi = $derived(caisse?.modes.find((m) => m.code === mode));

  async function erreur(e: unknown) {
    if (finie(e)) sessionFinie();
    else refus = phrase(e);
  }

  // La case unique : le moteur cherche dès deux lettres.
  function chercher() {
    clearTimeout(minuterie);
    const t = texte.trim();
    if (t.length < 2) {
      trouves = null;
      return;
    }
    minuterie = setTimeout(async () => {
      const n = ++recherche;
      const r = await lire<EleveACaisse[]>("/bureau/caisse/chercher", { texte: t });
      if (n === recherche) trouves = r;
    }, 250);
  }

  // Le montant tapé : chiffres seulement (« 100 000 » ou « 100000 »).
  const valeur = $derived(Number(montant.replace(/[^0-9]/g, "")) || 0);

  async function relire(garderSaisie: boolean) {
    const n = ++lecture;
    const c = await lire<Encaissement>("/bureau/caisse/encaissement", {
      inscriptions,
      montant: valeur > 0 ? valeur : null,
      frais: choisis,
    });
    if (!c || n !== lecture) return;
    caisse = c;
    // Un frère ajouté est pris dans l'année du reçu : le moteur rend la bonne inscription.
    inscriptions = c.eleves.map((e) => e.inscription);
    if (!garderSaisie) {
      mode = c.modes[0]?.code ?? "";
      payeur = c.payeur_propose;
      reference = "";
    }
  }

  // Un reçu ne règle qu'une année (D66) : on passe au compte de l'autre.
  async function autreAnnee(inscription: string) {
    inscriptions = [inscription];
    montant = "";
    choisis = null;
    refus = "";
    await relire(false);
    await tick();
    document.querySelector<HTMLInputElement>("#montant")?.focus();
  }

  async function choisir(e: EleveACaisse) {
    refus = "";
    const garder = ajout;
    if (ajout) {
      if (!inscriptions.includes(e.inscription)) inscriptions = [...inscriptions, e.inscription];
      ajout = false;
    } else {
      inscriptions = [e.inscription];
      montant = "";
      choisis = null;
    }
    texte = "";
    trouves = null;
    await relire(garder);
    await tick();
    document.querySelector<HTMLInputElement>("#montant")?.focus();
  }

  function taper() {
    clearTimeout(minuterie);
    minuterie = setTimeout(() => relire(true), 250);
  }

  // Cocher, décocher un frais : le moteur ne répartit que sur les frais cochés.
  async function cocher(frais: string) {
    if (!caisse) return;
    const coches = caisse.eleves.flatMap((e) => e.frais.filter((f) => f.choisi).map((f) => f.frais));
    choisis = coches.includes(frais) ? coches.filter((f) => f !== frais) : [...coches, frais];
    await relire(true);
  }

  async function toutRegler() {
    if (!caisse) return;
    montant = String(caisse.reste_choisi_gnf);
    await relire(true);
  }

  async function retirer(inscription: string) {
    inscriptions = inscriptions.filter((i) => i !== inscription);
    await relire(true);
  }

  async function encaisser(e: SubmitEvent) {
    e.preventDefault();
    if (!caisse?.envoi) return;
    envoi = true;
    refus = "";
    try {
      const fait = await moteur.appeler<{ id: string }>("/bureau/finances/encaisser", {
        demande: {
          ...caisse.envoi,
          date: null,
          mode,
          reference: modeChoisi?.reference_obligatoire ? reference : null,
          payeur,
          tuteur: payeur === caisse.payeur_propose ? caisse.tuteur : null,
        },
      });
      paiement = fait.id;
      recu = await lire<RecuAEcran>("/bureau/caisse/recu", { paiement: fait.id });
    } catch (err) {
      await erreur(err);
    } finally {
      envoi = false;
    }
  }

  // Pendant qu'on prépare le papier, on ne passe pas à l'élève suivant : ce reçu reviendrait.
  let papier = $state(false);
  async function imprimer() {
    papier = true;
    const r = await lire<RecuAEcran>("/bureau/caisse/recu", { paiement, imprimer: true });
    papier = false;
    if (!r) return;
    recu = r;
    await tick();
    window.print();
  }

  async function suivant() {
    recu = null;
    caisse = null;
    inscriptions = [];
    montant = "";
    choisis = null;
    await tick();
    document.querySelector<HTMLInputElement>("#chercher")?.focus();
  }
</script>

{#snippet rechercheEleve(etiquette: string)}
  <label class="champ recherche">
    <span class="etiquette">{etiquette}</span>
    <span class="saisie">
      <Search size={18} />
      <input
        id="chercher"
        bind:value={texte}
        oninput={chercher}
        placeholder="Nom de l'élève ou matricule"
        autocomplete="off"
      />
    </span>
  </label>
  {#if trouves}
    {#if trouves.length === 0}
      <p class="doux">Aucun élève trouvé.</p>
    {:else}
      <ul class="trouves">
        {#each trouves as e (e.inscription)}
          <li>
            <button class="trouve" onclick={() => choisir(e)} data-eleve={e.nom_affiche}>
              <Avatar nom={e.nom_affiche} />
              <span class="ev-texte">
                <span class="ev-titre">{e.nom_affiche}</span>
                <span class="doux">{e.detail}{e.matricule ? ` · ${e.matricule}` : ""}</span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
{/snippet}

{#if recu}
  <header class="bandeau">
    <div>
      <h1>Paiement enregistré</h1>
      <p><Receipt size={17} /><span>{recu.numero}</span></p>
    </div>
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
    <button class="secondaire" disabled={papier} onclick={imprimer}><Printer size={18} /><span>Imprimer</span></button>
    <button class="principal" disabled={papier} onclick={suivant}><User size={18} /><span>Élève suivant</span></button>
  </div>
{:else if caisse}
  <header class="bandeau">
    <div>
      <h1>{caisse.titre}</h1>
      <p><Wallet size={17} /><span>{caisse.reste_total}</span></p>
    </div>
    <button class="retour" onclick={suivant}><ArrowLeft size={17} /><span>Autre élève</span></button>
  </header>
  {#if refus}<Refus message={refus} />{/if}

  <div class="caisse">
    <section class="comptes">
      {#each caisse.eleves as e (e.inscription)}
        <div class="feuille compte">
          <div class="feuille-tete">
            <User size={18} />
            <span>{e.nom_affiche}{e.classe ? ` · ${e.classe}` : ""}</span>
            {#if caisse.eleves.length > 1}
              <button class="lien retirer" onclick={() => retirer(e.inscription)} aria-label={`Retirer ${e.nom_affiche}`}><X size={16} /></button>
            {/if}
          </div>
          {#if e.frais.length === 0}
            <p class="doux vide-compte">Aucun frais cette année.</p>
          {:else}
            <table class="frais">
              <thead><tr><th><span class="cache">Régler</span></th><th>Frais</th><th>Dû</th><th>Versé</th><th>Reste</th><th></th></tr></thead>
              <tbody>
                {#each e.frais as f, i (i)}
                  <tr class={[f.en_retard && "retard", f.regle && "regle", !f.choisi && !f.regle && "laisse"]}>
                    <td class="coche">
                      {#if !f.regle}
                        <input type="checkbox" checked={f.choisi} onchange={() => cocher(f.frais)} aria-label={`Régler ${f.libelle}`} />
                      {/if}
                    </td>
                    <td>{f.libelle}</td><td>{f.du}</td><td>{f.verse}</td><td><strong>{f.reste}</strong></td>
                    <td><span class={["pastille", f.regle ? "bon" : f.en_retard ? "attention" : "neutre"]}>{f.etat}</span></td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
          <p class={["reste", e.retard && "en-retard"]}>
            <strong>{e.reste}</strong>{#if e.retard}<span>{e.retard}</span>{/if}
          </p>
          {#each e.autres_annees as a (a.inscription)}
            <p class="info autre-annee"><Info size={18} /><span>{a.phrase}</span><button type="button" class="secondaire" onclick={() => autreAnnee(a.inscription)}>{a.bouton} <ArrowRight size={16} /></button></p>
          {/each}
        </div>
      {/each}
      {#if ajout}
        <div class="feuille ajout">{@render rechercheEleve("Un autre élève sur ce reçu")}</div>
      {:else}
        <button class="secondaire" onclick={() => (ajout = true)}><UserPlus size={18} /><span>Un autre élève sur ce reçu</span></button>
      {/if}
    </section>

    <form class="formulaire paiement" onsubmit={encaisser} aria-label="Paiement">
      <header class="entete">
        <span class="pastille-icone"><Banknote size={24} /></span>
        <div>
          <h1>Paiement</h1>
          <p>Cocher les frais à régler ; les échéances les plus anciennes passent d'abord.</p>
        </div>
      </header>
      <div class="corps">
        <label class="champ">
          <span class="etiquette">Montant</span>
          <span class="saisie montant">
            <Banknote size={18} />
            <input id="montant" bind:value={montant} oninput={taper} inputmode="numeric" placeholder="0" autocomplete="off" />
            <span class="unite">GNF</span>
          </span>
        </label>
        {#if caisse.reste_choisi_gnf > 0}
          <button type="button" class="lien tout-regler" onclick={toutRegler}>{caisse.reste_choisi}</button>
        {/if}
        {#if caisse.depassement}
          <p class="refus"><TriangleAlert size={18} /><span>{caisse.depassement}</span></p>
        {:else if caisse.repartition.length}
          <ul class="repartition">
            {#each caisse.repartition as l, i (i)}
              <li>
                <span>{l.libelle}{caisse.eleves.length > 1 ? ` · ${l.eleve}` : ""}</span><strong>{l.montant}</strong>
              </li>
            {/each}
          </ul>
        {/if}
        <label class="champ">
          <span class="etiquette">Mode</span>
          <span class="saisie">
            <Wallet size={18} />
            <select bind:value={mode}>
              {#each caisse.modes as m (m.code)}<option value={m.code}>{m.libelle}</option>{/each}
            </select>
          </span>
        </label>
        {#if modeChoisi?.reference_obligatoire}
          <label class="champ">
            <span class="etiquette">Numéro de transaction</span>
            <span class="saisie"><Hash size={18} /><input bind:value={reference} autocomplete="off" /></span>
          </label>
        {/if}
        <label class="champ">
          <span class="etiquette">Payé par</span>
          <span class="saisie"><User size={18} /><input bind:value={payeur} autocomplete="off" /></span>
        </label>
        <button class="principal" type="submit" disabled={!caisse.envoi || envoi || !payeur.trim()}>
          <CircleCheck size={19} /><span>{envoi ? "Un instant…" : (caisse.bouton ?? "Encaisser")}</span>
        </button>
      </div>
    </form>
  </div>
{:else}
  <header class="bandeau">
    <div>
      <h1>Encaisser</h1>
      <p><Wallet size={17} /><span>Chercher l'élève qui paie.</span></p>
    </div>
  </header>
  {#if refus}<Refus message={refus} />{/if}
  <div class="feuille ajout">{@render rechercheEleve("Élève")}</div>
{/if}
