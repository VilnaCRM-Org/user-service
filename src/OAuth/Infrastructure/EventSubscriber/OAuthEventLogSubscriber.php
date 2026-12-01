<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\OAuthUserCreatedEvent;
use App\OAuth\Domain\Event\OAuthUserSignedInEvent;
use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use Psr\Log\LoggerInterface;

final readonly class OAuthEventLogSubscriber implements DomainEventSubscriberInterface
{
    public function __construct(private LoggerInterface $logger)
    {
    }

    public function __invoke(object $event): void
    {
        if ($event instanceof OAuthUserCreatedEvent) {
            $this->logUserCreated($event);
        } elseif ($event instanceof OAuthUserSignedInEvent) {
            $this->logUserSignedIn($event);
        } elseif ($event instanceof SocialIdentityLinkedEvent) {
            $this->logSocialIdentityLinked($event);
        } elseif ($event instanceof SocialIdentityUnlinkedEvent) {
            $this->logSocialIdentityUnlinked($event);
        }
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{
     *     OAuthUserCreatedEvent::class,
     *     OAuthUserSignedInEvent::class,
     *     SocialIdentityLinkedEvent::class,
     *     SocialIdentityUnlinkedEvent::class
     * }
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [
            OAuthUserCreatedEvent::class,
            OAuthUserSignedInEvent::class,
            SocialIdentityLinkedEvent::class,
            SocialIdentityUnlinkedEvent::class,
        ];
    }

    private function logUserCreated(OAuthUserCreatedEvent $event): void
    {
        $this->logger->info('OAuth user created', [
            'event' => 'oauth.user_created',
            'userId' => $event->userId,
            'email' => $event->email,
            'provider' => $event->provider,
            'timestamp' => $event->occurredOn(),
        ]);
    }

    private function logUserSignedIn(OAuthUserSignedInEvent $event): void
    {
        $this->logger->info('OAuth user signed in', [
            'event' => 'oauth.user_signed_in',
            'userId' => $event->userId,
            'email' => $event->email,
            'provider' => $event->provider,
            'sessionId' => $event->sessionId,
            'timestamp' => $event->occurredOn(),
        ]);
    }

    private function logSocialIdentityLinked(SocialIdentityLinkedEvent $event): void
    {
        $this->logger->info('Social identity linked', [
            'event' => 'oauth.social_identity_linked',
            'userId' => $event->userId,
            'provider' => $event->provider,
            'sessionId' => $event->sessionId,
            'timestamp' => $event->occurredOn(),
        ]);
    }

    private function logSocialIdentityUnlinked(SocialIdentityUnlinkedEvent $event): void
    {
        $this->logger->info('Social identity unlinked', [
            'event' => 'oauth.social_identity_unlinked',
            'userId' => $event->userId,
            'provider' => $event->provider,
            'sessionId' => $event->sessionId,
            'timestamp' => $event->occurredOn(),
        ]);
    }
}
