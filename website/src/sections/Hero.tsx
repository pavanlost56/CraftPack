import { Button } from "@/components/ui/button";

import { ArrowDownToLine, BookOpen, ArrowDown } from "lucide-react";
import { Zipper } from "@/components/Zipper";
import { distribution, macInstaller, version } from "../config/site";

export function Hero() {
  return (
    <section id="mainHero" className="hero relative">
      <div className="wrap stage">
        <div className="intro relative z-10">
          <a className="version" href="#source">
            <i />
            Open source <span /> Built in Rust
          </a>
          <h1>
            <span>Archives,</span>
            <span>
              simplified<b>.</b>
            </span>
          </h1>
          <p>
            Create, browse, test and extract ZIP, 7Z and TAR archives with
            CraftPack. Everything stays on your desktop.
          </p>
          <div className="actions flex flex-wrap gap-3">
            <Button asChild>
              <a className="btn primary" href={macInstaller?.url ?? "#install"}>
                <ArrowDownToLine />
                {macInstaller ? "Download for Mac" : "Get CraftPack"}
              </a>
            </Button>
            <Button variant="outline" asChild>
              <a className="btn glass" href="#docs">
                <BookOpen /> Documentation
              </a>
            </Button>
          </div>
          <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm max-[740px]:justify-center max-[740px]:text-xs">
            {macInstaller && (
              <a className="hover:underline" href="#install">
                Apple Silicon only · macOS 12+ · Install guide
              </a>
            )}
            {distribution.links.Repository && (
              <a className="underline" href={distribution.links.Repository}>GitHub ↗</a>
            )}
          </div>
        </div>
        <Zipper />
      </div>
      <div className="wrap rail flex items-center">
        <a href="#features">
          <ArrowDown />
          Explore features
        </a>
        <div />
        <span>ZIP &nbsp; 7Z &nbsp; TAR &nbsp; / &nbsp; Source v{version}</span>
      </div>
    </section>
  );
}
