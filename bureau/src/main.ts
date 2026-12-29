import { mount } from "svelte";
import App from "./App.svelte";
import { appliquer, suivre } from "./lib/theme";
import "./style.css";

// Avant le premier dessin : l'écran ne passe pas du blanc au sombre sous les yeux.
appliquer();
suivre(() => undefined);
mount(App, { target: document.getElementById("app")! });
