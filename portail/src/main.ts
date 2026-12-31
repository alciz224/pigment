import { mount } from "svelte";
import App from "./App.svelte";
import "./style.css";

// Clair ou sombre : comme le téléphone (D-104). Rien n'est gardé sur l'appareil pour cela.
const nuit = window.matchMedia("(prefers-color-scheme: dark)");
const habiller = () => document.documentElement.classList.toggle("sombre", nuit.matches);
habiller();
nuit.addEventListener("change", habiller);
mount(App, { target: document.getElementById("app")! });
