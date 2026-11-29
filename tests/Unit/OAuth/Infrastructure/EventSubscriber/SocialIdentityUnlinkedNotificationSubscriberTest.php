<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityUnlinkedEvent;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityUnlinkedNotificationSubscriber;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Factory\EmailFactory;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Component\Mime\Email;
use Symfony\Contracts\Translation\TranslatorInterface;

final class SocialIdentityUnlinkedNotificationSubscriberTest extends UnitTestCase
{
    private MailerInterface&MockObject $mailer;
    private TranslatorInterface&MockObject $translator;
    private UserRepositoryInterface&MockObject $users;
    private SocialIdentityUnlinkedNotificationSubscriber $subscriber;

    /** @var array<int, array{string, array<string, string>}> */
    private array $translations = [];

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->mailer = $this->createMock(MailerInterface::class);
        $this->translator = $this->createMock(TranslatorInterface::class);
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->subscriber = new SocialIdentityUnlinkedNotificationSubscriber(
            $this->mailer,
            new EmailFactory(),
            $this->translator,
            $this->users,
        );
    }

    public function testMailsTheOwnerThatANewSignInMethodWasLinked(): void
    {
        $userId = $this->faker->uuid();
        $address = $this->faker->safeEmail();
        $this->stubOwner($userId, $address);
        $this->recordTranslations();
        $this->expectMailTo($address);

        ($this->subscriber)(new SocialIdentityUnlinkedEvent(
            $userId,
            'github',
            'session-id',
            $this->faker->uuid(),
        ));

        $this->assertSame(
            [
                ['email.social_identity.unlinked.subject', []],
                ['email.social_identity.unlinked.text', ['provider' => 'github']],
            ],
            $this->translations
        );
    }

    public function testSendsNothingWhenTheUserIsGone(): void
    {
        $this->users->method('findById')->willReturn(null);
        $this->mailer->expects($this->never())->method('send');

        ($this->subscriber)(new SocialIdentityUnlinkedEvent(
            $this->faker->uuid(),
            'github',
            'session-id',
            $this->faker->uuid(),
        ));
    }

    public function testSubscribesToTheUnlinkedEventOnly(): void
    {
        $this->assertSame(
            [SocialIdentityUnlinkedEvent::class],
            $this->subscriber->subscribedTo()
        );
    }

    private function stubOwner(string $userId, string $address): void
    {
        $this->users->method('findById')->with($userId)->willReturn(new User(
            $address,
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId),
        ));
    }

    private function recordTranslations(): void
    {
        $this->translator->expects($this->exactly(2))
            ->method('trans')
            ->willReturnCallback(function (string $key, array $params = []): string {
                $this->translations[] = [$key, $params];

                return $key . json_encode($params);
            });
    }

    private function expectMailTo(string $address): void
    {
        $this->mailer->expects($this->once())
            ->method('send')
            ->with($this->callback(
                static fn (Email $email): bool => $email->getTo()[0]->getAddress() === $address
                    && str_starts_with(
                        (string) $email->getSubject(),
                        'email.social_identity.unlinked.subject'
                    )
            ));
    }
}
