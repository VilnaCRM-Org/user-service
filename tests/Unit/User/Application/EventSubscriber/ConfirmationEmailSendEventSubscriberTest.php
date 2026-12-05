<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\EventSubscriber\ConfirmationEmailSentEventSubscriber;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Entity\ConfirmationTokenInterface;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use App\User\Domain\Factory\ConfirmationTokenFactory;
use App\User\Domain\Factory\ConfirmationTokenFactoryInterface;
use App\User\Domain\Factory\Event\ConfirmationEmailSendEventFactory;
use App\User\Domain\Factory\Event\ConfirmationEmailSendEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\TokenRepositoryInterface;
use App\User\Infrastructure\Factory\EmailFactory;
use Psr\Log\LoggerInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Component\Mime\Email;
use Symfony\Contracts\Translation\TranslatorInterface;

final class ConfirmationEmailSendEventSubscriberTest extends UnitTestCase
{
    private const FRONTEND_BASE_URL = 'https://app.example.com';

    private UserFactoryInterface $userFactory;
    private ConfirmationTokenFactoryInterface $confirmationTokenFactory;
    private UuidTransformer $uuidTransformer;
    private ConfirmationEmailSendEventFactoryInterface $sendEventFactory;
    private EmailFactoryInterface $emailFactory;
    private MailerInterface $mailer;
    private TokenRepositoryInterface $tokenRepository;
    private LoggerInterface $logger;
    private TranslatorInterface $translator;
    private EmailFactoryInterface $mockEmailFactory;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userFactory = new UserFactory();
        $this->confirmationTokenFactory = new ConfirmationTokenFactory(
            $this->faker->numberBetween(1, 10)
        );
        $this->uuidTransformer = new UuidTransformer(new UuidFactory());
        $this->sendEventFactory = new ConfirmationEmailSendEventFactory();
        $this->emailFactory = new EmailFactory();
        $this->mailer = $this->createMock(MailerInterface::class);
        $this->tokenRepository =
            $this->createMock(TokenRepositoryInterface::class);
        $this->logger = $this->createMock(LoggerInterface::class);
        $this->translator = $this->createMock(TranslatorInterface::class);
        $this->mockEmailFactory =
            $this->createMock(EmailFactoryInterface::class);
    }

    public function testInvoke(): void
    {
        $eventID = $this->faker->uuid();
        $emailAddress = $this->faker->email();
        $userId = $this->faker->uuid();
        $token = $this->confirmationTokenFactory->create($userId);
        $user = $this->userFactory->create(
            $emailAddress,
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($userId)
        );

        $event = $this->sendEventFactory->create($token, $user, $eventID);
        $email = $this->emailFactory->create(
            $emailAddress,
            $this->faker->title(),
            $token->getPlainToken(),
            'email/email_confirmation.html.twig'
        );

        $this->tokenRepository->expects($this->once())
            ->method('find')
            ->with($token->getPlainToken())
            ->willReturn($token);

        $this->testInvokeSetExpectations($token, $email, $emailAddress);

        $this->getSubscriber()->__invoke($event);
    }

    public function testInvokeSkipsAnEmailWhoseTokenIsNoLongerCurrent(): void
    {
        $token = $this->confirmationTokenFactory->create($this->faker->uuid());
        $event = new ConfirmationEmailSentEvent(
            (string) $token->getPlainToken(),
            $this->faker->email(),
            $this->faker->uuid()
        );

        $this->tokenRepository->expects($this->once())
            ->method('find')
            ->with($token->getPlainToken())
            ->willReturn(null);
        $this->tokenRepository->expects($this->never())->method('save');
        $this->mailer->expects($this->never())->method('send');
        $this->logger->expects($this->once())->method('info');

        $this->getSubscriber()->__invoke($event);
    }

    public function testSubscribedTo(): void
    {
        $this->assertSame(
            [ConfirmationEmailSentEvent::class],
            $this->getSubscriber()->subscribedTo()
        );
    }

    private function getSubscriber(): ConfirmationEmailSentEventSubscriber
    {
        return new ConfirmationEmailSentEventSubscriber(
            $this->mailer,
            $this->tokenRepository,
            $this->logger,
            $this->translator,
            $this->mockEmailFactory,
            new FrontendUrlFactory(self::FRONTEND_BASE_URL)
        );
    }

    private function testInvokeSetExpectations(
        ConfirmationTokenInterface $token,
        Email $email,
        string $emailAddress
    ): void {
        $tokenValue = (string) $token->getPlainToken();
        $subject = $email->getSubject();
        $confirmationUrl = self::FRONTEND_BASE_URL
            . '/confirm-email?token=' . urlencode($tokenValue);

        $this->tokenRepository->expects($this->never())->method('save');

        $this->setTranslatorExpectation($email, $confirmationUrl);

        $this->mockEmailFactory->expects($this->once())
            ->method('create')->with(
                $emailAddress,
                $subject,
                $confirmationUrl,
                'email/email_confirmation.html.twig',
                [
                    'confirmationUrl' => $confirmationUrl,
                ]
            )->willReturn($email);

        $this->mailer->expects($this->once())
            ->method('send')->with($this->equalTo($email));

        $this->logger->expects($this->once())
            ->method('info')
            ->with(
                'Confirmation email sent',
                [
                    'event' => 'user.confirmation_email.sent',
                    'userId' => $token->getUserID(),
                ]
            )
            ->willReturnCallback(
                static function (string $message, array $context) use ($emailAddress): void {
                    self::assertStringNotContainsString($emailAddress, $message);
                    self::assertStringNotContainsString(
                        $emailAddress,
                        json_encode($context, JSON_THROW_ON_ERROR)
                    );
                }
            );
    }

    private function setTranslatorExpectation(
        Email $email,
        string $confirmationUrl
    ): void {
        $this->translator->expects($this->exactly(2))
            ->method('trans')
            ->willReturnCallback(
                $this->expectSequential(
                    [
                        ['email.confirm.subject'],
                        [
                            'email.confirm.text',
                            ['confirmationUrl' => $confirmationUrl],
                        ],
                    ],
                    [$email->getSubject(), $confirmationUrl]
                )
            );
    }
}
