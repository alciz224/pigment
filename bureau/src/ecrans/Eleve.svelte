<script lang="ts">
  // « Trouver un élève » puis « Fiche de l'élève » (ECRANS.md § 5.4, B5 D-063) : une case de
  // recherche, puis la fiche — identité, ce qui demande attention, tuteurs, années dans l'école.
  // Tout le texte vient du moteur ; une pastille ouvre son écran s'il est dans le menu.
  import { onMount, tick } from "svelte";
  import type { EleveATrouver, FicheEleve } from "../lib/types";
  import Search from "@lucide/svelte/icons/search";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Phone from "@lucide/svelte/icons/phone";
  import Users from "@lucide/svelte/icons/users";
  import History from "@lucide/svelte/icons/history";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Wallet from "@lucide/svelte/icons/wallet";
  import CalendarX from "@lucide/svelte/icons/calendar-x";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import Star from "@lucide/svelte/icons/star";
  import Globe from "@lucide/svelte/icons/globe";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";

  let {
    lire,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    // Ouvrir un autre écran, avec l'inscription de l'élève quand il en a besoin (la caisse).
    ouvrir: (ecran: string, inscription?: string) => void;
    // Les écrans du menu de la personne : une pastille n'ouvre que ceux-là (D-056).
    visibles: string[];
  } = $props();

  let texte = $state("");
  let trouves = $state<EleveATrouver[] | null>(null);
  let fiche = $state<FicheEleve | null>(null);
  let recherche = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  onMount(() => document.querySelector<HTMLInputElement>("#chercher")?.focus());

  function chercher() {
    clearTimeout(minuterie);
    const t = texte.trim();
    if (t.length < 2) {
      trouves = null;
      return;
    }
    minuterie = setTimeout(async () => {
      const n = ++recherche;
      const r = await lire<EleveATrouver[]>("/bureau/trouver_eleves", { texte: t });
      if (n === recherche) trouves = r;
    }, 250);
  }

  async function choisir(e: EleveATrouver) {
    const f = await lire<FicheEleve>("/bureau/fiche_eleve", { eleve: e.eleve });
    if (f) fiche = f;
  }

  async function autre() {
    fiche = null;
    texte = "";
    trouves = null;
    await tick();
    document.querySelector<HTMLInputElement>("#chercher")?.focus();
  }

  const icones: Record<string, typeof Wallet> = {
    argent: Wallet,
    absences: CalendarX,
    incidents: ShieldAlert,
  };
</script>

{#if fiche}
  <header class="bandeau fiche-tete">
    <div class="fiche-identite">
      <span class="avatar-fiche">{fiche.nom_affiche.charAt(0)}</span>
      <div>
        <h1>{fiche.nom_affiche}</h1>
        <p>
          {fiche.identite}{fiche.matricule ? ` · ${fiche.matricule}` : ""}
        </p>
        <p class="fiche-classe">
          {fiche.classe ? `${fiche.classe} · ${fiche.annee}` : fiche.annee}
          {#if fiche.situation}<span class="puce">{fiche.situation}</span>{/if}
        </p>
      </div>
    </div>
    <button class="retour" onclick={autre}><ArrowLeft size={17} /><span>Autre élève</span></button>
  </header>

  {#if fiche.pastilles.length}
    <ul class="alertes-fiche">
      {#each fiche.pastilles.map((x) => ({ ...x, Icone: icones[x.code] ?? CircleCheck })) as p (p.code)}
        <li>
          {#if visibles.includes(p.ecran)}
            <button class={["alerte-fiche", p.code]} onclick={() => ouvrir(p.ecran, fiche?.inscription)}>
              <p.Icone size={18} /><span>{p.phrase}</span><ChevronRight size={16} />
            </button>
          {:else}
            <span class={["alerte-fiche", p.code]}><p.Icone size={18} /><span>{p.phrase}</span></span>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="tout-va"><CircleCheck size={18} /> Rien à signaler pour cet élève.</p>
  {/if}

  <div class="fiche-grille">
    <section class="feuille">
      <div class="feuille-tete"><Users size={18} /> Tuteurs</div>
      {#if fiche.tuteurs.length === 0}
        <p class="vide-compte doux">Aucun tuteur enregistré.</p>
      {:else}
        <ul class="tuteurs">
          {#each fiche.tuteurs as t (t.nom_affiche + t.lien)}
            <li class="tuteur">
              <span class="avatar-eleve">{t.nom_affiche.charAt(0)}</span>
              <span class="ev-texte">
                <span class="ev-titre">
                  {t.nom_affiche}
                  {#if t.principal}<span class="pastille neutre"><Star size={13} /> Contact principal</span>{/if}
                </span>
                <span class="doux">{t.lien}{t.portail ? " · accès au portail" : ""}</span>
              </span>
              {#if t.telephone}
                <span class="telephone"><Phone size={15} /> {t.telephone}</span>
              {:else}
                <span class="doux">Pas de téléphone</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="feuille">
      <div class="feuille-tete"><IdCard size={18} /> État civil</div>
      <dl class="etat-civil">
        <dt>Naissance</dt>
        <dd>{fiche.naissance ?? "Non renseignée"}</dd>
        <dt>Parents</dt>
        <dd>{fiche.parents ?? "Non renseignés"}</dd>
      </dl>
      <div class="feuille-tete sous"><History size={18} /> Dans l'école</div>
      <ol class="parcours">
        {#each fiche.parcours as a (a.annee + a.situation)}
          <li>
            <span class="parcours-annee">{a.annee}</span>
            <span>{a.classe ?? "Sans classe"}</span>
            <span class="doux">{a.situation}</span>
          </li>
        {/each}
      </ol>
    </section>
  </div>

  {#if visibles.includes("argent.encaisser")}
    <div class="actions-fiche">
      <button class="principal" onclick={() => ouvrir("argent.encaisser", fiche?.inscription)}>
        <Wallet size={18} /> Encaisser pour cet élève
      </button>
    </div>
  {/if}
{:else}
  <header class="bandeau">
    <div>
      <h1>Trouver un élève</h1>
      <p><Globe size={17} /> Nom ou matricule : la fiche s'ouvre d'un clic.</p>
    </div>
  </header>
  <div class="feuille ajout">
    <label class="champ recherche">
      <span class="etiquette">Élève</span>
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
                <span class="avatar-eleve">{e.nom_affiche.charAt(0)}</span>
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
  </div>
{/if}
