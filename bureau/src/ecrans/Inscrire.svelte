<script lang="ts">
  // « Inscrire un élève » (B7, D-065) : l'élève, sa classe, son tuteur, en une fois. Le moteur
  // propose les niveaux, les classes, la date ; il signale les élèves déjà connus qui
  // ressemblent (les réinscrire plutôt que créer une nouvelle fiche) ; une seule opération
  // inscrit, rattache le tuteur et place en classe.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EleveSemblable, FormulaireInscription, InscriptionFaite } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import User from "@lucide/svelte/icons/user";
  import School from "@lucide/svelte/icons/school";
  import Users from "@lucide/svelte/icons/users";
  import Phone from "@lucide/svelte/icons/phone";
  import Calendar from "@lucide/svelte/icons/calendar";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import Layers from "@lucide/svelte/icons/layers";
  import Heart from "@lucide/svelte/icons/heart";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import History from "@lucide/svelte/icons/history";
  import X from "@lucide/svelte/icons/x";
  import Wallet from "@lucide/svelte/icons/wallet";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string) => void;
    visibles: string[];
  } = $props();

  let f = $state<FormulaireInscription | null>(null);
  // L'élève
  let nom = $state("");
  let prenom = $state("");
  let sexe = $state<"F" | "M" | "">("");
  let naissance = $state("");
  let lieu = $state("");
  let connu = $state<EleveSemblable | null>(null);
  let semblables = $state<EleveSemblable[]>([]);
  // La classe
  let niveau = $state("");
  let serie = $state("");
  let classe = $state("");
  let entree = $state("");
  let redoublant = $state(false);
  // Le tuteur
  let lien = $state("mere");
  let tNom = $state("");
  let tPrenom = $state("");
  let telephone = $state("");

  let refus = $state("");
  let envoi = $state(false);
  let fait = $state<InscriptionFaite | null>(null);
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let lecture = 0;

  onMount(async () => {
    f = await lire<FormulaireInscription>("/bureau/inscription/formulaire");
    if (f) entree = f.date_entree;
    await tick();
    document.querySelector<HTMLInputElement>("#nom")?.focus();
  });

  const niveauChoisi = $derived(f?.niveaux.find((n) => n.code === niveau));
  const classes = $derived(
    niveauChoisi?.classes.filter((c) => !niveauChoisi.series.length || !serie || c.serie === serie) ?? [],
  );
  const cycles = $derived([...new Set(f?.niveaux.map((n) => n.cycle) ?? [])]);
  const pret = $derived(
    !!niveau &&
      (!niveauChoisi?.series.length || !!serie) &&
      (!!connu || (!!nom.trim() && !!prenom.trim() && !!sexe)),
  );

  // Le nom tapé : le moteur cherche les élèves déjà connus qui ressemblent.
  function taperNom() {
    clearTimeout(minuterie);
    // Pas de suggestion périmée pendant la frappe.
    semblables = [];
    lecture++;
    if (nom.trim().length < 2) {
      semblables = [];
      return;
    }
    minuterie = setTimeout(async () => {
      const n = ++lecture;
      const r = await lire<EleveSemblable[]>("/bureau/inscription/semblables", { nom: nom.trim(), prenom: prenom.trim() });
      if (n === lecture) semblables = r ?? [];
    }, 300);
  }

  function choisirNiveau() {
    serie = "";
    classe = "";
  }

  async function inscrire(e: SubmitEvent) {
    e.preventDefault();
    if (!pret) return;
    envoi = true;
    refus = "";
    const tuteur =
      tNom.trim() || tPrenom.trim()
        ? { nom: tNom, prenom: tPrenom, telephone: telephone.trim() || null, lien }
        : null;
    try {
      fait = await moteur.appeler<InscriptionFaite>("/bureau/inscription/inscrire", {
        demande: {
          nouveau: connu
            ? null
            : {
                nom,
                prenom,
                sexe,
                date_naissance: naissance || null,
                lieu_naissance: lieu.trim() || null,
                nom_pere: null,
                nom_mere: null,
              },
          connu: connu?.eleve ?? null,
          niveau,
          serie: serie || null,
          classe: classe || null,
          date_entree: entree || null,
          redoublant,
          tuteur,
        },
      });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function autre() {
    fait = null;
    nom = prenom = naissance = lieu = tNom = tPrenom = telephone = "";
    sexe = "";
    connu = null;
    semblables = [];
    classe = "";
    redoublant = false;
    refus = "";
    f = await lire<FormulaireInscription>("/bureau/inscription/formulaire");
    await tick();
    document.querySelector<HTMLInputElement>("#nom")?.focus();
  }
</script>

{#if fait}
  <header class="bandeau">
    <div>
      <h1>{fait.titre}</h1>
      <p><CircleCheck size={17} /> Inscription enregistrée</p>
    </div>
  </header>
  <section class="feuille inscrit">
    <ul class="details-inscrit">
      {#each fait.details as d (d)}
        <li><CircleCheck size={18} /> {d}</li>
      {/each}
    </ul>
    {#if fait.avertissements.length}
      <ul class="avertissements">
        {#each fait.avertissements as a (a)}
          <li><TriangleAlert size={17} /> {a}</li>
        {/each}
      </ul>
    {/if}
    <div class="actions-inscrit">
      {#if visibles.includes("argent.encaisser")}
        <button class="secondaire" onclick={() => ouvrir("argent.encaisser", fait?.inscription)}><Wallet size={17} /> Encaisser</button>
      {/if}
      <button class="principal" onclick={autre}><UserPlus size={18} /> Inscrire un autre élève</button>
    </div>
  </section>
{:else if f}
  <header class="bandeau">
    <div>
      <h1>{f.titre}</h1>
      <p><UserPlus size={17} /> L'élève, sa classe, son tuteur : en une fois.</p>
    </div>
  </header>
  {#if f.bloque}
    <div class="vide"><TriangleAlert size={34} /><p>{f.bloque}</p></div>
  {:else}
    <form class="inscription" onsubmit={inscrire} aria-label="Inscription">
      <div class="colonne">
      <section class="formulaire">
        <header class="entete">
          <span class="pastille-icone"><User size={24} /></span>
          <div>
            <h1>L'élève</h1>
            <p>Un élève déjà connu se réinscrit : pas de nouvelle fiche.</p>
          </div>
        </header>
        <div class="corps">
          {#if connu}
            <div class="reinscription">
              <History size={20} />
              <span class="ev-texte">
                <span class="ev-titre">Réinscription de {connu.nom_affiche}</span>
                <span class="doux">{connu.detail}</span>
              </span>
              <button type="button" class="lien" onclick={() => (connu = null)} aria-label="Annuler la réinscription"><X size={18} /></button>
            </div>
          {:else}
            <div class="deux">
              <label class="champ">
                <span class="etiquette">Nom</span>
                <span class="saisie"><User size={18} /><input id="nom" bind:value={nom} oninput={taperNom} autocomplete="off" placeholder="BAH" /></span>
              </label>
              <label class="champ">
                <span class="etiquette">Prénom</span>
                <span class="saisie"><input id="prenom" bind:value={prenom} oninput={taperNom} autocomplete="off" placeholder="Aïssatou" /></span>
              </label>
            </div>
            {#if semblables.length}
              <div class="semblables" role="region" aria-label="Déjà connus">
                <p class="semblables-titre"><History size={16} /> Déjà connu de l'école ?</p>
                {#each semblables as s (s.eleve)}
                  <div class="semblable">
                    <span class="ev-texte">
                      <span class="ev-titre">{s.nom_affiche}</span>
                      <span class="doux">{s.detail}</span>
                    </span>
                    {#if s.deja_inscrit}
                      <span class="pastille neutre">{s.deja}</span>
                    {:else}
                      <button type="button" class="secondaire" onclick={() => (connu = s)}>Réinscrire</button>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
            <div class="champ">
              <span class="etiquette">Sexe</span>
              <div class="bascule" role="radiogroup" aria-label="Sexe">
                <button type="button" role="radio" aria-checked={sexe === "F"} class={[sexe === "F" && "actif"]} onclick={() => (sexe = "F")}>Fille</button>
                <button type="button" role="radio" aria-checked={sexe === "M"} class={[sexe === "M" && "actif"]} onclick={() => (sexe = "M")}>Garçon</button>
              </div>
            </div>
            <div class="deux">
              <label class="champ">
                <span class="etiquette">Date de naissance</span>
                <span class="saisie"><Calendar size={18} /><input type="date" bind:value={naissance} /></span>
              </label>
              <label class="champ">
                <span class="etiquette">Lieu de naissance <span class="facultatif">facultatif</span></span>
                <span class="saisie"><MapPin size={18} /><input bind:value={lieu} placeholder="Conakry" /></span>
              </label>
            </div>
          {/if}
        </div>
      </section>

      <section class="formulaire">
        <header class="entete">
          <span class="pastille-icone"><Users size={24} /></span>
          <div>
            <h1>Le tuteur</h1>
            <p>Le contact principal. Même nom et même téléphone : la fiche connue est reprise.</p>
          </div>
        </header>
        <div class="corps">
          <label class="champ">
            <span class="etiquette">Lien</span>
            <span class="saisie"><Heart size={18} />
              <select bind:value={lien}>{#each f.liens as l (l.code)}<option value={l.code}>{l.libelle}</option>{/each}</select>
            </span>
          </label>
          <div class="deux">
            <label class="champ">
              <span class="etiquette">Nom</span>
              <span class="saisie"><User size={18} /><input id="tuteur-nom" bind:value={tNom} autocomplete="off" placeholder="BAH" /></span>
            </label>
            <label class="champ">
              <span class="etiquette">Prénom</span>
              <span class="saisie"><input id="tuteur-prenom" bind:value={tPrenom} autocomplete="off" placeholder="Mariama" /></span>
            </label>
          </div>
          <label class="champ">
            <span class="etiquette">Téléphone <span class="facultatif">facultatif</span></span>
            <span class="saisie"><Phone size={18} /><input id="telephone" bind:value={telephone} inputmode="tel" placeholder="622 00 00 00" /></span>
          </label>
        </div>
      </section>

      </div>
      <div class="colonne collante">
      <section class="formulaire">
        <header class="entete">
          <span class="pastille-icone"><School size={24} /></span>
          <div>
            <h1>La classe</h1>
            <p>{f.peut_placer ? "Sans classe, l'élève attend la répartition." : "La classe se choisit à la répartition."}</p>
          </div>
        </header>
        <div class="corps">
          <label class="champ">
            <span class="etiquette">Niveau</span>
            <span class="saisie"><Layers size={18} />
              <select id="niveau" bind:value={niveau} onchange={choisirNiveau}>
                <option value="" disabled>Choisir le niveau</option>
                {#each cycles as c (c)}
                  <optgroup label={c}>
                    {#each f.niveaux.filter((n) => n.cycle === c) as n (n.code)}<option value={n.code}>{n.libelle}</option>{/each}
                  </optgroup>
                {/each}
              </select>
            </span>
          </label>
          {#if niveauChoisi?.series.length}
            <label class="champ">
              <span class="etiquette">Série</span>
              <span class="saisie"><select bind:value={serie} onchange={() => (classe = "")}>
                <option value="" disabled>Choisir la série</option>
                {#each niveauChoisi.series as s (s.code)}<option value={s.code}>{s.libelle}</option>{/each}
              </select></span>
            </label>
          {/if}
          {#if f.peut_placer}
            <label class="champ">
              <span class="etiquette">Classe</span>
              <span class="saisie"><School size={18} />
                <select id="classe" bind:value={classe} disabled={!niveau}>
                  <option value="">Sans classe pour l'instant</option>
                  {#each classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
                </select>
              </span>
            </label>
          {/if}
          <label class="champ">
            <span class="etiquette">Date d'entrée</span>
            <span class="saisie"><Calendar size={18} /><input type="date" bind:value={entree} min={f.debut} max={f.fin} /></span>
          </label>
          <label class="case">
            <input type="checkbox" bind:checked={redoublant} />
            <span><RotateCcw size={16} /> Redouble ce niveau</span>
          </label>
        </div>
      </section>

      <div class="envoi-inscription">
        {#if refus}<Refus message={refus} />{/if}
        <button class="principal" type="submit" disabled={!pret || envoi}>
          <UserPlus size={18} /> {connu ? "Réinscrire" : "Inscrire"}
        </button>
      </div>
      </div>
    </form>
  {/if}
{/if}
