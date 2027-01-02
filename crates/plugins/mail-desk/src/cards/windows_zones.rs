//! Windows' names of time zones, which Outlook writes into calendars, and the names that the rest of the world has. They
//! are what Windows itself says of them (`TimeZoneInfo.TryConvertWindowsIdToIanaId`).

/// " Standard Time" is left out in each of the names.
const ZONES: &str = "\
    Afghanistan=Asia/Kabul|Alaskan=America/Anchorage|Alberta=America/Edmonton|Aleutian=America/Adak|\
    Altai=Asia/Barnaul|Arab=Asia/Riyadh|Arabian=Asia/Dubai|Arabic=Asia/Baghdad|Argentina=America/Buenos_Aires|\
    Astrakhan=Europe/Astrakhan|Atlantic=America/Halifax|Aus Central W.=Australia/Eucla|AUS Central=Australia/Darwin|\
    AUS Eastern=Australia/Sydney|Azerbaijan=Asia/Baku|Azores=Atlantic/Azores|Bahia=America/Bahia|\
    Bangladesh=Asia/Dhaka|Belarus=Europe/Minsk|Bougainville=Pacific/Bougainville|British Columbia=America/Vancouver|\
    Canada Central=America/Regina|Cape Verde=Atlantic/Cape_Verde|Caucasus=Asia/Yerevan|\
    Cen. Australia=Australia/Adelaide|Central (Mexico)=America/Mexico_City|Central America=America/Guatemala|\
    Central Asia=Asia/Almaty|Central Brazilian=America/Cuiaba|Central Europe=Europe/Budapest|\
    Central European=Europe/Warsaw|Central Pacific=Pacific/Guadalcanal|Central=America/Chicago|\
    Chatham Islands=Pacific/Chatham|China=Asia/Shanghai|Cuba=America/Havana|Dateline=Etc/GMT+12|\
    E. Africa=Africa/Nairobi|E. Australia=Australia/Brisbane|E. Europe=Europe/Chisinau|\
    E. South America=America/Sao_Paulo|Easter Island=Pacific/Easter|Eastern (Mexico)=America/Cancun|\
    Eastern=America/New_York|Egypt=Africa/Cairo|Ekaterinburg=Asia/Yekaterinburg|Fiji=Pacific/Fiji|FLE=Europe/Kiev|\
    Georgian=Asia/Tbilisi|GMT=Europe/London|Greenland=America/Godthab|Greenwich=Atlantic/Reykjavik|\
    GTB=Europe/Bucharest|Haiti=America/Port-au-Prince|Hawaiian=Pacific/Honolulu|India=Asia/Calcutta|Iran=Asia/Tehran|\
    Israel=Asia/Jerusalem|Jordan=Asia/Amman|Kaliningrad=Europe/Kaliningrad|Kamchatka=Asia/Kamchatka|Korea=Asia/Seoul|\
    Libya=Africa/Tripoli|Line Islands=Pacific/Kiritimati|Lord Howe=Australia/Lord_Howe|Magadan=Asia/Magadan|\
    Magallanes=America/Punta_Arenas|Manitoba=America/Winnipeg|Marquesas=Pacific/Marquesas|Mauritius=Indian/Mauritius|\
    Mid-Atlantic=Atlantic/South_Georgia|Middle East=Asia/Beirut|Montevideo=America/Montevideo|\
    Morocco=Africa/Casablanca|Mountain (Mexico)=America/Chihuahua|Mountain=America/Denver|Myanmar=Asia/Rangoon|\
    N. Central Asia=Asia/Novosibirsk|Namibia=Africa/Windhoek|Nepal=Asia/Katmandu|New Zealand=Pacific/Auckland|\
    Newfoundland=America/St_Johns|Norfolk=Pacific/Norfolk|North Asia East=Asia/Irkutsk|North Asia=Asia/Krasnoyarsk|\
    North Korea=Asia/Pyongyang|Omsk=Asia/Omsk|Pacific (Mexico)=America/Tijuana|Pacific SA=America/Santiago|\
    Pacific=America/Los_Angeles|Pakistan=Asia/Karachi|Paraguay=America/Asuncion|Qyzylorda=Asia/Qyzylorda|\
    Romance=Europe/Paris|Russia Time Zone 10=Asia/Srednekolymsk|Russia Time Zone 11=Asia/Kamchatka|\
    Russia Time Zone 3=Europe/Samara|Russian=Europe/Moscow|SA Eastern=America/Cayenne|SA Pacific=America/Bogota|\
    SA Western=America/La_Paz|Saint Pierre=America/Miquelon|Sakhalin=Asia/Sakhalin|Samoa=Pacific/Apia|\
    Sao Tome=Africa/Sao_Tome|Saratov=Europe/Saratov|SE Asia=Asia/Bangkok|Singapore=Asia/Singapore|\
    South Africa=Africa/Johannesburg|South Sudan=Africa/Juba|Sri Lanka=Asia/Colombo|Sudan=Africa/Khartoum|\
    Syria=Asia/Damascus|Taipei=Asia/Taipei|Tasmania=Australia/Hobart|Tocantins=America/Araguaina|Tokyo=Asia/Tokyo|\
    Tomsk=Asia/Tomsk|Tonga=Pacific/Tongatapu|Transbaikal=Asia/Chita|Turkey=Europe/Istanbul|\
    Turks And Caicos=America/Grand_Turk|Ulaanbaatar=Asia/Ulaanbaatar|US Eastern=America/Indianapolis|\
    US Mountain=America/Phoenix|UTC-02=Etc/GMT+2|UTC-08=Etc/GMT+8|UTC-09=Etc/GMT+9|UTC-11=Etc/GMT+11|\
    UTC+12=Etc/GMT-12|UTC+13=Etc/GMT-13|UTC=Etc/UTC|Venezuela=America/Caracas|Vladivostok=Asia/Vladivostok|\
    Volgograd=Europe/Volgograd|W. Australia=Australia/Perth|W. Central Africa=Africa/Lagos|W. Europe=Europe/Berlin|\
    W. Mongolia=Asia/Hovd|West Asia=Asia/Tashkent|West Bank=Asia/Hebron|West Pacific=Pacific/Port_Moresby|\
    Yakutsk=Asia/Yakutsk|Yukon=America/Whitehorse";

/// The name that the world has for a zone of Windows': "Europe/Berlin" for "W. Europe Standard Time".
#[must_use]
pub fn named_by_windows(name: &str) -> Option<&'static str> {
    let name = name.replacen(" Standard Time", "", 1);
    let mut zones = ZONES.split('|').filter_map(|zone| zone.split_once('='));
    zones.find(|(own, _)| *own == name).map(|(_, zone)| zone)
}
