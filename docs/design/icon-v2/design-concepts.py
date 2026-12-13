"""Original, letter-free Glint icon studies. Only writes this design folder."""
from pathlib import Path

HERE = Path(__file__).resolve().parent

SHARED = '''
  <filter id="shadow" x="-40%" y="-40%" width="180%" height="190%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="23"/></filter>
  <filter id="soft" x="-50%" y="-50%" width="200%" height="200%" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="12"/></filter>
  <linearGradient id="darkTile" x1="180" y1="70" x2="760" y2="950" gradientUnits="userSpaceOnUse"><stop stop-color="#303339"/><stop offset=".36" stop-color="#161a20"/><stop offset="1" stop-color="#0c111a"/></linearGradient>
  <linearGradient id="lightTile" x1="240" y1="70" x2="740" y2="950" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff"/><stop offset=".64" stop-color="#eef2f6"/><stop offset="1" stop-color="#d7e0eb"/></linearGradient>
  <linearGradient id="tileRim" x1="260" y1="60" x2="800" y2="940" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity=".23"/><stop offset=".5" stop-color="#ffffff" stop-opacity=".025"/><stop offset="1" stop-color="#b1cbef" stop-opacity=".09"/></linearGradient>
  <clipPath id="tileClip"><rect x="56" y="56" width="912" height="912" rx="226"/></clipPath>
'''


def svg(name, defs, drawing, light=False):
    tile = 'lightTile' if light else 'darkTile'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1024" height="1024" viewBox="0 0 1024 1024" role="img" aria-label="Glint — {name}">
<defs>{SHARED}{defs}</defs>
<rect x="56" y="68" width="912" height="912" rx="226" fill="#051323" opacity=".2" filter="url(#soft)"/>
<rect x="56" y="56" width="912" height="912" rx="226" fill="url(#{tile})"/>
<g clip-path="url(#tileClip)">{drawing}</g>
<rect x="58" y="58" width="908" height="908" rx="224" fill="none" stroke="url(#tileRim)" stroke-width="2"/>
</svg>'''


capsule_defs = '''
  <linearGradient id="rimBody" x1="450" y1="342" x2="518" y2="686" gradientUnits="userSpaceOnUse">
    <stop stop-color="#dde9ed"/><stop offset=".16" stop-color="#7d9da9"/><stop offset=".42" stop-color="#203c4b"/><stop offset=".66" stop-color="#10435b"/><stop offset=".83" stop-color="#6dc5d4"/><stop offset="1" stop-color="#c4f7fc"/>
  </linearGradient>
  <linearGradient id="side" x1="450" y1="430" x2="450" y2="715" gradientUnits="userSpaceOnUse"><stop stop-color="#122333"/><stop offset=".72" stop-color="#184960"/><stop offset="1" stop-color="#b1eaf2"/></linearGradient>
  <linearGradient id="aperture" x1="450" y1="421" x2="540" y2="638" gradientUnits="userSpaceOnUse"><stop stop-color="#08161e"/><stop offset=".56" stop-color="#142833"/><stop offset="1" stop-color="#254b5b"/></linearGradient>
  <linearGradient id="edge" x1="299" y1="357" x2="691" y2="652" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity=".93"/><stop offset=".47" stop-color="#ccecf7" stop-opacity=".17"/><stop offset="1" stop-color="#e8ffff" stop-opacity=".82"/></linearGradient>
  <linearGradient id="beam" x1="342" y1="495" x2="688" y2="513" gradientUnits="userSpaceOnUse"><stop stop-color="#49a2b8" stop-opacity=".04"/><stop offset=".24" stop-color="#88e9f7"/><stop offset=".59" stop-color="#f0ffff"/><stop offset="1" stop-color="#96dfed" stop-opacity=".04"/></linearGradient>
  <linearGradient id="reflection" x1="190" y1="377" x2="845" y2="399" gradientUnits="userSpaceOnUse"><stop stop-color="#e8fcff" stop-opacity="0"/><stop offset=".3" stop-color="#ffffff" stop-opacity=".8"/><stop offset=".58" stop-color="#eafcff" stop-opacity=".34"/><stop offset="1" stop-color="#e8fcff" stop-opacity="0"/></linearGradient>
  <radialGradient id="aura" cx="523" cy="609" r="332" gradientUnits="userSpaceOnUse"><stop stop-color="#4c9bb5" stop-opacity=".12"/><stop offset="1" stop-color="#55a3af" stop-opacity="0"/></radialGradient>
  <clipPath id="face"><rect x="166" y="355" width="692" height="310" rx="155"/></clipPath>
'''
capsule = '''
  <rect x="80" y="80" width="870" height="870" fill="url(#aura)"/>
  <g transform="rotate(-28 512 512)">
    <rect x="166" y="398" width="692" height="310" rx="155" fill="#00070c" opacity=".8" filter="url(#shadow)"/>
    <rect x="166" y="375" width="692" height="310" rx="155" fill="url(#side)"/>
    <rect x="166" y="355" width="692" height="310" rx="155" fill="url(#rimBody)"/>
    <rect x="166" y="355" width="692" height="310" rx="155" fill="none" stroke="url(#edge)" stroke-width="4"/>
    <rect x="227" y="416" width="570" height="187" rx="93.5" fill="url(#aperture)"/>
    <rect x="227" y="416" width="570" height="187" rx="93.5" fill="none" stroke="#081923" stroke-opacity=".3" stroke-width="5"/>
    <path d="M246 510C246 566 282 588 333 588H692C740 588 778 562 778 511" fill="none" stroke="#a3edff" stroke-opacity=".22" stroke-width="3"/>
    <rect x="331" y="500" width="362" height="22" rx="11" fill="#52dff8" opacity=".29" filter="url(#soft)"/>
    <rect x="326" y="499" width="372" height="16" rx="8" fill="url(#beam)"/>
    <path d="M206 438C225 397 266 375 321 375H701C761 375 794 393 816 433" fill="none" stroke="url(#reflection)" stroke-width="8" stroke-linecap="round"/>
  </g>
'''

prism_defs = '''
  <path id="crystal" d="M461 245C485 205 537 205 561 245L793 633C824 686 797 729 738 729H284C225 729 198 686 229 633Z"/>
  <clipPath id="crystalClip"><use xlink:href="#crystal"/></clipPath>
  <linearGradient id="glass" x1="308" y1="270" x2="685" y2="779" gradientUnits="userSpaceOnUse"><stop stop-color="#e8fcff"/><stop offset=".4" stop-color="#90d4ec"/><stop offset="1" stop-color="#85a0e4"/></linearGradient>
  <linearGradient id="leftFace" x1="494" y1="240" x2="277" y2="679" gradientUnits="userSpaceOnUse"><stop stop-color="#eeffff" stop-opacity=".7"/><stop offset=".45" stop-color="#95d9e9" stop-opacity=".36"/><stop offset="1" stop-color="#278cac" stop-opacity=".68"/></linearGradient>
  <linearGradient id="rightFace" x1="639" y1="351" x2="575" y2="686" gradientUnits="userSpaceOnUse"><stop stop-color="#fbfdff" stop-opacity=".85"/><stop offset=".42" stop-color="#c0dcff" stop-opacity=".75"/><stop offset="1" stop-color="#9cbbfb" stop-opacity=".8"/></linearGradient>
  <linearGradient id="baseFace" x1="329" y1="616" x2="698" y2="750" gradientUnits="userSpaceOnUse"><stop stop-color="#4778b3" stop-opacity=".62"/><stop offset=".57" stop-color="#839cde" stop-opacity=".78"/><stop offset="1" stop-color="#bbb6ef" stop-opacity=".64"/></linearGradient>
  <linearGradient id="side" x1="364" y1="620" x2="679" y2="785" gradientUnits="userSpaceOnUse"><stop stop-color="#4d9cac"/><stop offset="1" stop-color="#8192ce"/></linearGradient>
  <linearGradient id="rim" x1="404" y1="261" x2="664" y2="751" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff"/><stop offset=".35" stop-color="#ecffff" stop-opacity=".62"/><stop offset="1" stop-color="#f6f1ff" stop-opacity=".82"/></linearGradient>
  <radialGradient id="reflection" cx="388" cy="372" r="222" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity=".65"/><stop offset="1" stop-color="#ffffff" stop-opacity="0"/></radialGradient>
'''
prism = '''
  <ellipse cx="513" cy="780" rx="246" ry="31" fill="#536e9a" opacity=".2" filter="url(#shadow)"/>
  <use xlink:href="#crystal" transform="translate(0 27)" fill="#35537d" opacity=".2" filter="url(#shadow)"/>
  <use xlink:href="#crystal" transform="translate(0 15)" fill="url(#side)"/>
  <use xlink:href="#crystal" fill="url(#glass)"/>
  <g clip-path="url(#crystalClip)">
    <path d="M511 218L212 711L500 536Z" fill="url(#leftFace)"/>
    <path d="M511 218L500 536L816 711Z" fill="url(#rightFace)"/>
    <path d="M212 711L500 536L816 711Z" fill="url(#baseFace)"/>
    <rect x="200" y="200" width="640" height="550" fill="url(#reflection)"/>
    <path d="M508 256L500 536L768 697M500 536L253 697" stroke="#e7fcff" stroke-opacity=".34" stroke-width="3" fill="none" stroke-linejoin="round"/>
  </g>
  <use xlink:href="#crystal" fill="none" stroke="url(#rim)" stroke-width="4"/>
  <path d="M264 631L473 283C488 255 511 244 534 256" stroke="#f7ffff" stroke-opacity=".7" stroke-width="5" fill="none" stroke-linecap="round"/>
  <path d="M292 714H727" stroke="#e0eaff" stroke-opacity=".7" stroke-width="4" fill="none" stroke-linecap="round"/>
'''

flow_defs = '''
  <path id="flow" d="M753 282C792 365 799 460 771 546C728 690 614 778 472 778C346 778 241 680 241 558C241 430 328 329 455 295C515 279 572 280 616 299C645 312 649 346 630 367C615 385 591 391 568 384C521 367 483 373 447 391C382 424 345 484 345 552C345 619 397 676 471 676C574 676 654 611 677 518C701 426 685 350 664 306C652 282 676 255 704 256C727 256 743 262 753 282Z"/>
  <clipPath id="flowClip"><use xlink:href="#flow"/></clipPath>
  <linearGradient id="glass" x1="414" y1="284" x2="674" y2="795" gradientUnits="userSpaceOnUse"><stop stop-color="#dffffa"/><stop offset=".24" stop-color="#80d8d2"/><stop offset=".49" stop-color="#389fbe"/><stop offset=".72" stop-color="#4d8dcb"/><stop offset="1" stop-color="#afbbfa"/></linearGradient>
  <linearGradient id="side" x1="490" y1="298" x2="538" y2="819" gradientUnits="userSpaceOnUse"><stop stop-color="#2b787e"/><stop offset=".56" stop-color="#164961"/><stop offset="1" stop-color="#7f95cb"/></linearGradient>
  <radialGradient id="shadowFace" cx="712" cy="431" r="228" gradientUnits="userSpaceOnUse"><stop stop-color="#20425f" stop-opacity=".58"/><stop offset=".58" stop-color="#1c6384" stop-opacity=".22"/><stop offset="1" stop-color="#326e85" stop-opacity="0"/></radialGradient>
  <radialGradient id="shine" cx="401" cy="331" r="278" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity=".58"/><stop offset="1" stop-color="#ffffff" stop-opacity="0"/></radialGradient>
  <linearGradient id="rim" x1="345" y1="301" x2="691" y2="767" gradientUnits="userSpaceOnUse"><stop stop-color="#f0fff9" stop-opacity=".82"/><stop offset=".51" stop-color="#c4faff" stop-opacity=".17"/><stop offset="1" stop-color="#e6eaff" stop-opacity=".76"/></linearGradient>
  <linearGradient id="highlight" x1="288" y1="370" x2="605" y2="333" gradientUnits="userSpaceOnUse"><stop stop-color="#ecfffb" stop-opacity="0"/><stop offset=".34" stop-color="#ffffff" stop-opacity=".75"/><stop offset="1" stop-color="#e0fff9" stop-opacity="0"/></linearGradient>
'''
flow = '''
  <use xlink:href="#flow" transform="translate(0 30)" fill="#020b17" opacity=".78" filter="url(#shadow)"/>
  <use xlink:href="#flow" transform="translate(0 14)" fill="url(#side)"/>
  <use xlink:href="#flow" fill="url(#glass)"/>
  <g clip-path="url(#flowClip)">
    <rect x="218" y="240" width="580" height="560" fill="url(#shadowFace)"/>
    <rect x="218" y="240" width="580" height="560" fill="url(#shine)"/>
  </g>
  <use xlink:href="#flow" fill="none" stroke="url(#rim)" stroke-width="3.5"/>
  <path d="M295 416C332 360 388 325 458 311C513 299 562 305 599 319" fill="none" stroke="url(#highlight)" stroke-width="6" stroke-linecap="round"/>
  <path d="M330 697C370 740 418 760 474 760C556 760 625 729 676 671" fill="none" stroke="#d9e9ff" stroke-opacity=".35" stroke-width="4" stroke-linecap="round"/>
'''

panels_defs = '''
  <linearGradient id="rear" x1="353" y1="259" x2="706" y2="704" gradientUnits="userSpaceOnUse"><stop stop-color="#e9dfff" stop-opacity=".7"/><stop offset=".35" stop-color="#aca4e9" stop-opacity=".58"/><stop offset=".7" stop-color="#6d8fe2" stop-opacity=".48"/><stop offset="1" stop-color="#849bee" stop-opacity=".7"/></linearGradient>
  <linearGradient id="rearSide" x1="520" y1="400" x2="610" y2="744" gradientUnits="userSpaceOnUse"><stop stop-color="#64649b"/><stop offset="1" stop-color="#3f5a9c"/></linearGradient>
  <linearGradient id="front" x1="264" y1="385" x2="555" y2="794" gradientUnits="userSpaceOnUse"><stop stop-color="#e9ffff" stop-opacity=".87"/><stop offset=".3" stop-color="#b1e9f2" stop-opacity=".61"/><stop offset=".63" stop-color="#67b9d6" stop-opacity=".3"/><stop offset="1" stop-color="#87d3e6" stop-opacity=".78"/></linearGradient>
  <linearGradient id="frontSide" x1="389" y1="410" x2="464" y2="795" gradientUnits="userSpaceOnUse"><stop stop-color="#5e8b9e"/><stop offset=".47" stop-color="#174660"/><stop offset="1" stop-color="#88cdd9"/></linearGradient>
  <linearGradient id="rim" x1="283" y1="389" x2="641" y2="810" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity=".85"/><stop offset=".49" stop-color="#d0f2ff" stop-opacity=".2"/><stop offset="1" stop-color="#dcffff" stop-opacity=".76"/></linearGradient>
  <radialGradient id="frontReflection" cx="336" cy="408" r="348" gradientUnits="userSpaceOnUse"><stop stop-color="#f4ffff" stop-opacity=".6"/><stop offset=".38" stop-color="#c6f8ff" stop-opacity=".14"/><stop offset="1" stop-color="#b1eaff" stop-opacity="0"/></radialGradient>
  <clipPath id="frontClip"><rect x="231" y="382" width="438" height="407" rx="103"/></clipPath>
  <linearGradient id="top" x1="274" y1="401" x2="624" y2="438" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff" stop-opacity="0"/><stop offset=".19" stop-color="#ffffff" stop-opacity=".76"/><stop offset=".73" stop-color="#ffffff" stop-opacity=".3"/><stop offset="1" stop-color="#ffffff" stop-opacity="0"/></linearGradient>
'''
panels = '''
  <g transform="rotate(13 558 469)">
    <rect x="342" y="280" width="430" height="457" rx="104" fill="#03070f" opacity=".56" filter="url(#shadow)"/>
    <rect x="342" y="252" width="430" height="457" rx="104" fill="url(#rearSide)" opacity=".56"/>
    <rect x="342" y="239" width="430" height="457" rx="104" fill="url(#rear)"/>
    <rect x="342" y="239" width="430" height="457" rx="104" fill="none" stroke="#ebeaff" stroke-opacity=".5" stroke-width="3.5"/>
    <path d="M363 344C363 289 401 259 447 259H664" fill="none" stroke="#f6f3ff" stroke-opacity=".54" stroke-width="5" stroke-linecap="round"/>
  </g>
  <g transform="rotate(-11 450 586)">
    <rect x="231" y="414" width="438" height="407" rx="103" fill="#000713" opacity=".54" filter="url(#shadow)"/>
    <rect x="231" y="396" width="438" height="407" rx="103" fill="url(#frontSide)" opacity=".75"/>
    <rect x="231" y="382" width="438" height="407" rx="103" fill="url(#front)"/>
    <g clip-path="url(#frontClip)"><rect x="231" y="382" width="438" height="407" fill="url(#frontReflection)"/></g>
    <rect x="231" y="382" width="438" height="407" rx="103" fill="none" stroke="url(#rim)" stroke-width="3.5"/>
    <path d="M253 482C253 426 286 403 335 403H552C592 403 617 417 633 447" fill="none" stroke="url(#top)" stroke-width="6" stroke-linecap="round"/>
    <path d="M281 746C296 763 311 771 338 771H558C607 771 638 740 648 710" fill="none" stroke="#ddffff" stroke-opacity=".46" stroke-width="3.5" stroke-linecap="round"/>
  </g>
'''

for name, defs, drawing, light in [
    ('01-floating-island', capsule_defs, capsule, False),
    ('02-prism', prism_defs, prism, True),
    ('03-glass-panels', panels_defs, panels, False),
]:
    (HERE / f'{name}.svg').write_text(svg(name, defs, drawing, light), encoding='utf-8')
    print(HERE / f'{name}.svg')
