import { Bound, Commute, Leave, Leg, Walk } from './models';
import { legId, legName, placeName } from './names';
import { Connection, Fix, Next, duration, isRide, next, riding, until } from './timeline';
import { LONDON, Track, commuteTrack, homeTrack, rideTrack } from './track';
import { Trip, isOver } from './trips';
import {
  arrivesAt,
  city,
  clockAt,
  clockIn,
  dayIn,
  dayKey,
  dayWord,
  daysFrom,
  isCancelled,
  late,
  leavesAt,
  longDay,
  sameClock,
  weekday,
} from './when';

/** The top of the screen: a question in small, its answer in large. */
export interface Answer {
  /** "Leave by", "Gates close", "In Paris at". */
  say: string;
  /** "08:27", "now", "5 days". */
  value: string;
  /** What to know next: "in 12 min". */
  lead: string | null;
  /** Quieter: "at work 09:09". */
  rest: string | null;
  /** What is wrong with it: "12 min late". */
  wrong: string | null;
}

/**
 * What the reader needs now, and what belongs on the screen under it. One
 * thing decides: the ride under way, then the way home, the station, the next
 * departure when it is near, the commute, and only then what is further off.
 */
export interface Moment {
  /** The bar's title. */
  title: string;
  answer: Answer | null;
  track: Track | null;
  /** The booking whose ticket is on the screen. */
  ticket: Leg | null;
  /** The ride under way. */
  aboard: Leg | null;
  /** The change after it. */
  change: Connection | null;
  /** The walk to the next station. */
  walk: Walk | null;
  commute: Commute | null;
  /** The trip, and the day of it, whose line is drawn, from the row below
   *  `after` when what stands above it is said already. */
  trip: Trip | null;
  day: string | null;
  after: string | null;
}

const NOTHING: Moment = {
  title: 'Travel',
  answer: null,
  track: null,
  ticket: null,
  aboard: null,
  change: null,
  walk: null,
  commute: null,
  trip: null,
  day: null,
  after: null,
};

/** A departure is the thing to know from this long before setting off for it,
 *  an event from this long before it starts. */
const NEAR_MS = 4 * 3_600_000;
const EVENT_NEAR_MS = 2 * 3_600_000;
/** The ticket is on the screen from this long before what nobody said when to
 *  be there for: a train, and a concert's doors. */
const RIDE_DUE_MS = 20 * 60_000;
const EVENT_DUE_MS = 60 * 60_000;
/** An event with no end is taken to last this long. */
const EVENT_MS = 3 * 3_600_000;
/** A plan to set off made longer ahead than this is said as "about". */
const ROUGH_MS = 3 * 3_600_000;

const list = (...parts: (string | null | false | undefined)[]): string | null =>
  parts.filter(Boolean).join(' · ') || null;

/** "in 1 h 21", with whose clock the answer is on when it is not the reader's:
 *  "Paris time, in 1 h 21". */
function countdown(at: Date, now: Date, zone: string, reader: string): string {
  const other = sameClock(at.toISOString(), zone, reader) ? '' : `${city(zone)} time, `;
  return `${other}${until(at, now)}`;
}

function isOnTime(leg: Leg, end: 'departure' | 'arrival'): boolean {
  const call = leg.status?.[end];
  return !!leg.status?.real_time && !!call?.expected && !late(call);
}

/** How it leaves, in words: "platform 5 · on time". */
function leaves(leg: Leg): string | null {
  const track = leg.status?.departure?.track;
  return list(track && `platform ${track}`, isOnTime(leg, 'departure') && 'on time');
}

const lateBy = (leg: Leg, end: 'departure' | 'arrival'): string | null => {
  const minutes = late(leg.status?.[end]);
  return minutes ? `${duration(minutes)} late` : null;
};

/** The way home once a journey's last train is in, until the server's `until`. */
function homeward(legs: Leg[], now: Date): { leg: Leg; way: Leave } | null {
  const ways = legs.flatMap((leg) => {
    const [way, arrived] = [leg.home_way, arrivesAt(leg)];
    const on = way?.until && arrived && new Date(arrived) <= now && now < new Date(way.until);
    return on ? [{ leg, way }] : [];
  });
  return ways.at(-1) ?? null;
}

/** The event under way, and when it ends: its ticket is still asked for. */
function attending(legs: Leg[], now: Date): { leg: Leg; ends: Date } | null {
  for (const leg of legs) {
    const from = leg.kind === 'event' && !leg.cancelled ? leg.starts.utc : null;
    if (!from) continue;
    const ends = new Date(leg.ends.utc ?? Date.parse(from) + EVENT_MS);
    if (new Date(from) <= now && now < ends) return { leg, ends };
  }
  return null;
}

/** On the way home, or with the train behind you: "Home by". */
function homeAnswer(way: Leave, zone: string, now: Date, reader: string): Answer {
  const at = way.arrives ?? way.at;
  return {
    say: way.arrives ? 'Home by' : 'Leave for home at',
    value: clockIn(at, zone),
    lead: countdown(new Date(at), now, zone, reader),
    rest: way.car_arrives ? `by car ${clockIn(way.car_arrives, zone)}` : null,
    wrong: null,
  };
}

/** At the station, or due there: the next deadline there. */
function gateAnswer(n: Next, now: Date, reader: string): Answer {
  const { leg } = n;
  const zone = leg.starts.zone ?? reader;
  const departs = clockAt(leg.starts, leg.status?.departure, reader).time;
  const gates = n.stage === 'gates';
  const verb = isRide(leg) ? 'Leaves' : 'Starts';
  return {
    say: gates ? 'Gates close' : `${verb} at`,
    value: gates ? clockIn(n.at, zone) : departs,
    lead: countdown(n.at, now, zone, reader),
    rest: list(gates && `leaves ${departs}`, leaves(leg)),
    wrong: lateBy(leg, 'departure'),
  };
}

/** Ahead of a departure, today or tomorrow: when to set off for it, else when
 *  to be there, else when it goes. */
function departureAnswer(n: Next, day: 'today' | 'tomorrow', now: Date, reader: string): Answer {
  const { leg } = n;
  const zone = leg.starts.zone ?? reader;
  const on = day === 'today' ? '' : ' tomorrow';
  const name = legName(leg);
  const departs = clockAt(leg.starts, leg.status?.departure, reader).time;
  const lead = (at: Date) => (day === 'today' ? countdown(at, now, zone, reader) : null);
  const wrong = lateBy(leg, 'departure');

  if (leg.leave && !n.here) {
    const at = new Date(leg.leave.at);
    const car = leg.leave.by_car && new Date(leg.leave.by_car) > now ? leg.leave.by_car : null;
    const by = car ? `by car ${clockIn(car, zone)}` : null;
    if (at <= now) {
      const there = n.source === 'departure' ? `for ${name} at ${departs}` : `be there by ${clockIn(n.beThere, zone)}`;
      return { say: 'Leave', value: 'now', lead: there, rest: by, wrong };
    }
    const about = at.getTime() - now.getTime() > ROUGH_MS ? 'about' : 'at';
    return { say: `Leave${on} ${about}`, value: clockIn(at, zone), lead: lead(at), rest: by, wrong };
  }
  if (n.stage === 'arrive') {
    const there = `e at ${placeName(leg.from)} by`;
    return {
      say: on ? `Tomorrow, b${there}` : `B${there}`,
      value: clockIn(n.at, zone),
      lead: lead(n.at),
      rest: leg.walk ? `${duration(leg.walk.minutes)} walk` : `${name} at ${departs}`,
      wrong,
    };
  }
  const ride = isRide(leg);
  return {
    say: ride ? `${name} leaves${on} at` : `Starts${on} at`,
    value: departs,
    lead: lead(new Date(leavesAt(leg) ?? n.at)),
    rest: ride ? list(`from ${placeName(leg.from)}`, leaves(leg)) : placeName(leg.to) || null,
    wrong,
  };
}

const THERE: Record<Bound, string> = { work: 'at work', home: 'home' };

/** The commute: when to leave, whether you will catch it, when you are there. */
function commuteAnswer(c: Commute, now: Date): Answer {
  const first = c.catches.at(0);
  if (!first) {
    return { say: 'TfL has', value: 'no trains', lead: `from ${c.station} for hours`, rest: null, wrong: null };
  }
  const at = (t: string) => clockIn(t, LONDON);
  const there = `${THERE[c.bound]} ${at(first.arrives)}`;
  const wrong = c.longer_min ? `${c.longer_min} min longer than usual` : null;
  const departs = { value: at(first.departs), lead: until(new Date(first.departs), now), rest: there, wrong };
  switch (c.phase) {
    case 'aboard':
      return {
        say: c.bound === 'work' ? 'At work at' : 'Home at',
        value: at(first.arrives),
        lead: until(new Date(first.arrives), now),
        rest: first.towards && `towards ${first.towards}`,
        wrong: null,
      };
    case 'station':
      return { say: `${first.line}${first.towards ? ` towards ${first.towards}` : ''}`, ...departs };
    case 'way':
      return { say: `You’ll catch the ${first.line} at`, ...departs };
    case 'start':
      return new Date(first.leave_by) <= now
        ? { say: 'Leave', value: 'now', lead: `for the ${at(first.departs)}`, rest: there, wrong }
        : { say: 'Leave by', value: at(first.leave_by), lead: until(new Date(first.leave_by), now), rest: there, wrong };
  }
}

/** Between two days of a trip: where you are, and until when. */
function awayAnswer(trip: Trip, today: string, reader: string): Answer | null {
  const arrived = trip.legs.filter((l) => isRide(l) && dayKey(l.starts, reader) <= today).at(-1);
  const town = arrived?.to?.town ?? trip.title;
  const the = /^(United |Netherlands$|Czech Republic$)/.test(town) ? 'the ' : '';
  const onward = trip.legs.find((l) => isRide(l) && dayKey(l.starts, reader) > today);
  const last = onward ? dayKey(onward.starts, reader) : trip.last;
  if (last <= today) return null;
  const { time } = onward ? clockAt(onward.starts, null, reader) : { time: '' };
  return {
    say: `In ${the}${town} until`,
    value: dayWord(last, today),
    lead: onward ? `${legName(onward)}${time ? ` at ${time}` : ''}` : null,
    rest: null,
    wrong: null,
  };
}

/** A ride or an event of today of which only the day is known. */
function untimedAnswer(leg: Leg): Answer {
  const ride = isRide(leg);
  const place = placeName(ride ? leg.from : leg.to);
  return {
    say: ride ? `${legName(leg)} leaves` : legName(leg),
    value: 'today',
    lead: null,
    rest: place && (ride ? `from ${place}` : place),
    wrong: null,
  };
}

/** "5 days", "3 weeks", "2 months". */
function howLong(days: number): string {
  if (days < 14) return `${days} days`;
  if (days < 61) return `${Math.floor(days / 7)} weeks`;
  return `${Math.floor(days / 30.44)} months`;
}

/** What matters now, from everything booked and the commute as planned. */
export function momentOf(
  trips: Trip[],
  commute: Commute | null,
  now: Date,
  reader: string,
  fix: Fix | null = null,
): Moment {
  const legs = trips.flatMap((t) => t.legs);
  const tripOf = (leg: Leg) => trips.find((t) => t.legs.includes(leg)) ?? null;
  const today = dayIn(now, reader);

  const ride = riding(legs, now);
  if (ride) {
    const { leg } = ride;
    const zone = leg.ends.zone ?? reader;
    return {
      ...NOTHING,
      title: legName(leg),
      answer: {
        say: `In ${leg.to?.town ?? placeName(leg.to)} at`,
        value: clockAt(leg.ends, leg.status?.arrival, reader).time,
        lead: countdown(ride.arrives, now, zone, reader),
        rest: isOnTime(leg, 'arrival') ? 'on time' : null,
        wrong: lateBy(leg, 'arrival'),
      },
      track: rideTrack(ride, reader),
      aboard: leg,
      change: ride.then,
      trip: tripOf(leg),
      day: dayKey(leg.starts, reader),
      after: `${legId(leg)}|end`,
    };
  }

  const home = homeward(legs, now);
  if (home) {
    const zone = home.leg.ends.zone ?? reader;
    return {
      ...NOTHING,
      title: 'Going home',
      answer: homeAnswer(home.way, zone, now, reader),
      track: homeTrack(home.way, zone),
      trip: tripOf(home.leg),
    };
  }

  const event = attending(legs, now);
  if (event) {
    const { leg, ends } = event;
    const zone = leg.starts.zone ?? reader;
    return {
      ...NOTHING,
      title: legName(leg),
      answer: {
        say: leg.ends.utc ? 'Until' : 'Since',
        value: leg.ends.utc ? clockIn(ends, zone) : clockAt(leg.starts, null, reader).time,
        lead: leg.ends.utc ? countdown(ends, now, zone, reader) : null,
        rest: placeName(leg.to) || null,
        wrong: null,
      },
      ticket: leg,
      trip: tripOf(leg),
    };
  }

  const n = next(legs, now, fix);
  const trip = n && tripOf(n.leg);
  const day = n && dayKey(n.leg.starts, reader);
  if (n && trip) {
    const early = n.source !== 'departure' ? 0 : isRide(n.leg) ? RIDE_DUE_MS : EVENT_DUE_MS;
    if (n.here || now.getTime() >= n.beThere.getTime() - early) {
      const at = n.leg.from ?? n.leg.to;
      return {
        ...NOTHING,
        title: placeName(at) || trip.title,
        answer: gateAnswer(n, now, reader),
        ticket: n.leg,
        trip,
        day,
        after: legId(n.leg),
      };
    }
    const setOff = Date.parse(n.leg.leave?.at ?? n.beThere.toISOString());
    const word = daysFrom(dayIn(now, n.leg.starts.zone ?? reader), day ?? today);
    const near = setOff - now.getTime() < (isRide(n.leg) ? NEAR_MS : EVENT_NEAR_MS);
    if (near || (!commute && word <= 1)) {
      return {
        ...NOTHING,
        title: trip.title,
        answer: departureAnswer(n, word <= 0 ? 'today' : 'tomorrow', now, reader),
        walk: n.leg.walk,
        trip,
        day,
      };
    }
  }

  if (commute) {
    return {
      ...NOTHING,
      title: weekday(today),
      answer: commuteAnswer(commute, now),
      track: commuteTrack(commute, now),
      commute,
    };
  }

  // A booking of today that names no hour is its whole day's.
  const untimed = legs.find(
    (l) =>
      (isRide(l) || l.kind === 'event') && !isCancelled(l) && !leavesAt(l) && dayKey(l.starts, reader) === today,
  );
  const current = untimed ? tripOf(untimed) : trips.find((t) => t.first <= today && !isOver(t, now, reader));
  const answer = untimed ? untimedAnswer(untimed) : current && awayAnswer(current, today, reader);
  if (current && answer) return { ...NOTHING, title: current.title, answer, trip: current, day: today };

  const ahead = trips.find((t) => t.first > today);
  if (!ahead) return NOTHING;
  const days = daysFrom(today, ahead.first);
  return {
    ...NOTHING,
    answer: {
      say: days === 1 ? 'Next trip' : 'Next trip in',
      value: days === 1 ? 'tomorrow' : howLong(days),
      lead: longDay(ahead.first, today),
      rest: null,
      wrong: null,
    },
  };
}
