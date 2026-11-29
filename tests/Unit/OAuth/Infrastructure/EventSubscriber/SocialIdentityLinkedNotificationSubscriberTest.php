<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Infrastructure\EventSubscriber;

use App\OAuth\Domain\Event\SocialIdentityLinkedEvent;
use App\OAuth\Infrastructure\EventSubscriber\SocialIdentityLinkedNotificationSubscriber;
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

final class SocialIdentityLinkedNotificationSubscriberTest extends UnitTestCase
{
    private MailerInterface&MockObject $mailer;
    private TranslatorInterface&MockObject $translator;
    private UserRepositoryInterface&MockObject $users;
    private SocialIdentityLinkedNotificationSubscriber $subscriber;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->mailer = $this->createMock(MailerInterface::class);
        $this->translator = $this->createMock(TranslatorInterface::class);
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->subscriber = new SocialIdentityLinkedNotificationSubscriber(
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
        $this->users->method('findById')->with($userId)->willReturn(new User(
            $address,
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($userId),
        ));
        $translations = [];
        $this->translator->expects($this->exactly(2))
            ->method('trans')
            ->willReturnCallback(
                static function (string $key, array $params = []) use (&$translations): string {
                    $translations[] = [$key, $params];

                    return $key . json_encode($params);
                }
            );
        $this->mailer->expects($this->once())
            ->method('send')
            ->with($this->callback(
                static fn (Email $email): bool => $email->getTo()[0]->getAddress() === $address
                    && str_starts_with(
                        (string) $email->getSubject(),
                        'email.social_identity.linked.subject'
                    )
            ));

        ($this->subscriber)(new SocialIdentityLinkedEvent(
            $userId,
            'github',
            $this->faker->uuid(),
        ));

        $this->assertSame(
            [
                ['email.social_identity.linked.subject', []],
                ['email.social_identity.linked.text', ['provider' => 'github']],
            ],
            $translations
        );
    }

    public function testSendsNothingWhenTheUserIsGone(): void
    {
        $this->users->method('findById')->willReturn(null);
        $this->mailer->expects($this->never())->method('send');

        ($this->subscriber)(new SocialIdentityLinkedEvent(
            $this->faker->uuid(),
            'github',
            $this->faker->uuid(),
        ));
    }

    public function testSubscribesToTheLinkedEventOnly(): void
    {
        $this->assertSame(
            [SocialIdentityLinkedEvent::class],
            $this->subscriber->subscribedTo()
        );
    }
}
