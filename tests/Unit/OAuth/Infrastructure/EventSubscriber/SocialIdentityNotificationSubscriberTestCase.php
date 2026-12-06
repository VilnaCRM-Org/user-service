<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityNotificationSubscriber;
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

abstract class SocialIdentityNotificationSubscriberTestCase extends UnitTestCase
{
    protected MailerInterface&MockObject $mailer;
    protected TranslatorInterface&MockObject $translator;
    protected UserRepositoryInterface&MockObject $users;

    /** @var SocialIdentityNotificationSubscriber&callable */
    protected $subscriber;

    /** @var array<int, array{string, array<string, string>}> */
    private array $translations = [];

    /**
     * @return SocialIdentityNotificationSubscriber&callable
     */
    abstract protected function createSubscriber(
        MailerInterface $mailer,
        EmailFactory $emailFactory,
        TranslatorInterface $translator,
        UserRepositoryInterface $users,
    ): SocialIdentityNotificationSubscriber;

    abstract protected function createEvent(string $userId, string $provider): object;

    /** @return class-string */
    abstract protected function eventClass(): string;

    abstract protected function translationPrefix(): string;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->mailer = $this->createMock(MailerInterface::class);
        $this->translator = $this->createMock(TranslatorInterface::class);
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->subscriber = $this->createSubscriber(
            $this->mailer,
            new EmailFactory(),
            $this->translator,
            $this->users,
        );
    }

    final public function testMailsTheOwnerAboutTheChange(): void
    {
        $userId = $this->faker->uuid();
        $address = $this->faker->safeEmail();
        $this->stubOwner($userId, $address);
        $this->recordTranslations();
        $this->expectMailTo($address);

        ($this->subscriber)($this->createEvent($userId, 'facebook'));

        $prefix = $this->translationPrefix();
        $this->assertSame(
            [
                [$prefix . '.subject', []],
                [$prefix . '.text', ['provider' => 'facebook']],
            ],
            $this->translations
        );
    }

    final public function testSendsNothingWhenTheUserIsGone(): void
    {
        $this->users->method('findById')->willReturn(null);
        $this->mailer->expects($this->never())->method('send');

        ($this->subscriber)($this->createEvent($this->faker->uuid(), 'github'));
    }

    final public function testSubscribesToItsEventOnly(): void
    {
        $this->assertSame(
            [$this->eventClass()],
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
        $subjectKey = $this->translationPrefix() . '.subject';
        $this->mailer->expects($this->once())
            ->method('send')
            ->with($this->callback(
                static fn (Email $email): bool => $email->getTo()[0]->getAddress() === $address
                    && str_starts_with((string) $email->getSubject(), $subjectKey)
            ));
    }
}
